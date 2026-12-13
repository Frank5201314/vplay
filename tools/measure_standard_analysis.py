"""Replay the frozen V-Play file/cursor cohort against a local analysis build."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
from queue import Empty, Queue
import re
from statistics import median
import subprocess
from threading import Thread
import time
from urllib.error import HTTPError
from urllib.request import ProxyHandler, Request, build_opener


class ApiError(RuntimeError):
    pass


class LocalVPlay:
    def __init__(self, executable, board, layout):
        self.command_line = [str(executable), '--board', str(board), '--layout', str(layout), '--no-open']
        self.proc = None
        self.url = ''
        self.token = ''
        self.opener = build_opener(ProxyHandler({}))

    def __enter__(self):
        self.proc = subprocess.Popen(
            self.command_line, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            encoding='utf-8', errors='replace', creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0),
        )
        ready = Queue()

        def read_url():
            for line in self.proc.stdout:
                found = re.fullmatch(r'LOCAL_URL=(http://127\.0\.0\.1:\d+)', line.strip().rstrip('/'))
                if found:
                    ready.put(found.group(1))
                    return
            ready.put('')

        Thread(target=read_url, daemon=True).start()
        try:
            self.url = ready.get(timeout=20)
            if not self.url:
                raise ApiError('V-Play exited before announcing its local address')
            html = self.request('/')
            token = re.search(rb'name="vplay-token" content="([0-9a-f]+)"', html)
            if not token:
                raise ApiError('V-Play home page has no local token')
            self.token = token.group(1).decode('ascii')
            return self
        except Empty as error:
            self.close()
            raise ApiError('V-Play startup timed out') from error
        except BaseException:
            self.close()
            raise

    def __exit__(self, *unused):
        self.close()

    def close(self):
        if self.proc.poll() is None:
            self.proc.terminate()
        try:
            self.proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait(timeout=5)
        self.proc.stdout.close()

    def request(self, path, body=None):
        request = Request(
            self.url + path,
            data=None if body is None else json.dumps(body).encode('utf-8'),
            headers={'X-VPlay-Token': self.token, 'Content-Type': 'application/json'},
        )
        try:
            with self.opener.open(request, timeout=30) as response:
                return response.read()
        except HTTPError as error:
            try:
                reason = json.loads(error.read()).get('error')
            except ValueError:
                reason = error.reason
            raise ApiError(f'{path} HTTP {error.code}: {reason}') from error

    def state(self):
        return json.loads(self.request('/api/state'))

    def transition(self, revision, operation, **fields):
        return json.loads(self.request('/api/command', {'revision': revision, 'op': operation, **fields}))

    def result(self, initial, timeout):
        report = initial
        deadline = time.monotonic() + timeout
        while report.get('status') == 'running':
            if time.monotonic() >= deadline:
                raise ApiError('client polling deadline exceeded')
            time.sleep(0.04)
            report = json.loads(self.request('/api/analysis'))
            if report.get('id') != initial.get('id'):
                raise ApiError('analysis job ID changed during a case')
        return report


def load_cohort(baseline, jgs_dir, limit, full_only=False):
    seen = set()
    games = {}
    with baseline.open(encoding='utf-8-sig') as table:
        for line in table:
            if not line.strip():
                continue
            case = json.loads(line)
            if full_only and case['pieces'] != 100:
                continue
            name, cursor = case['file'], case['cursor']
            if Path(name).name != name or Path(name).suffix.lower() != '.jgs' or cursor < 0:
                raise ValueError(f'invalid replay case: {name!r} at {cursor}')
            key = name, cursor
            if key in seen:
                raise ValueError(f'duplicate replay case: {name!r} at {cursor}')
            seen.add(key)
            path = jgs_dir / name
            if not path.is_file():
                raise FileNotFoundError(path)
            games.setdefault(path, []).append(case)
            if limit is not None and len(seen) == limit:
                break
    if not games:
        raise ValueError('empty replay cohort')
    return games


def measure_game(args, game):
    path, cases = game
    with LocalVPlay(args.executable, args.board, args.layout) as server:
        state = server.transition(server.state()['revision'], 'import_jgs', name=path.name,
                                  bytes=list(path.read_bytes()), perspective=0)
        state = server.transition(state['revision'], 'dark_view', perspective=None)
        output = []
        for case in cases:
            cursor = case['cursor']
            state = server.transition(state['revision'], 'seek', cursor=cursor)
            played = state['history'][cursor]
            if played != case['played'] or len(state['history']) != case['moves']:
                raise ValueError(f'board/replay corpus mismatch in {path.name} at cursor {cursor}')
            actor = played['seat']
            order = [(actor + delta) % 4 for delta in range(4)]
            row = {'file': path.name, 'cursor': cursor, 'root_seat': actor, 'order': order,
                   'pieces': len(state['pieces']), 'seat_defeated': state.get('defeated')}
            options = dict(root_seat=actor, order=order, rules_profile='standard')
            if args.depth is not None:
                options['max_depth'] = args.depth
            if args.time_ms is not None:
                options['time_ms'] = args.time_ms
            if args.nodes is not None:
                options['node_budget'] = args.nodes
            started = time.perf_counter()
            try:
                result = server.transition(state['revision'], 'analysis_start', **options)['analysis']
                report = server.result(result, max(30, (args.time_ms or 5000) / 1000 + 10))
                row.update({key: report.get(key) for key in ('status', 'completed_depth', 'elapsed_ms', 'stats', 'stop_reason')})
                row['report_parameters'] = report.get('parameters')
                row['candidates'] = len(report.get('candidates') or [])
                row['blocked'] = sorted({branch['field'] for branch in report.get('blocked') or []})
            except ApiError as error:
                row['error'] = str(error)
            row['api_elapsed_ms'] = (time.perf_counter() - started) * 1000
            output.append(row)
        return output


def summarize(rows):
    result = {}
    for scope, cases in (
        ('all', rows), ('full_opening', [row for row in rows if row['pieces'] == 100]),
        ('with_defeat', [row for row in rows if any(row['seat_defeated'] or [])]),
    ):
        scored = [row for row in cases if row.get('candidates')]
        nodes = [row['stats']['search_nodes'] for row in scored]
        rates = [1000 * row['stats']['search_nodes'] / row['elapsed_ms'] for row in scored if row['elapsed_ms']]
        result[scope] = {'positions': len(cases), 'scored': len(scored),
                         'depths': dict(sorted(Counter(row['completed_depth'] for row in scored).items())),
                         'median_ms': median(row['elapsed_ms'] for row in scored) if scored else None,
                         'median_nodes': median(nodes) if nodes else None,
                         'median_nodes_per_second': median(rates) if rates else None}
    return result


def main():
    repo = Path(__file__).resolve().parent.parent
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('executable', type=Path)
    parser.add_argument('jgs_dir', type=Path)
    parser.add_argument('baseline', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--board', type=Path, default=repo / 'data/vplay-board.json')
    parser.add_argument('--layout', type=Path, default=repo / 'data/board-layout.json')
    parser.add_argument('--workers', type=int, default=1)
    parser.add_argument('--depth', type=int, help='omit to measure the server default')
    parser.add_argument('--time-ms', type=int, help='omit to measure the server default')
    parser.add_argument('--nodes', type=int)
    parser.add_argument('--limit', type=int)
    parser.add_argument('--full-only', action='store_true', help='select only the frozen 100-piece positions')
    args = parser.parse_args()
    args.executable, args.board, args.layout = (p.resolve(strict=True) for p in (args.executable, args.board, args.layout))
    games = load_cohort(args.baseline, args.jgs_dir, args.limit, args.full_only)
    rows = []
    with args.output.open('x', encoding='utf-8') as output, ThreadPoolExecutor(max_workers=args.workers) as pool:
        for game_rows in pool.map(lambda game: measure_game(args, game), games.items()):
            rows.extend(game_rows)
            for row in game_rows:
                output.write(json.dumps(row, ensure_ascii=False) + '\n')
            output.flush()
    print(json.dumps({'workers': args.workers, **summarize(rows)}, ensure_ascii=False, sort_keys=True))


if __name__ == '__main__':
    main()
