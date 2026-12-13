"""Summarize observed checks and actual Rust drawing output; preserve failed gates."""
import hashlib
import json
import re
import zipfile
from pathlib import Path


def read(path):
    return json.loads(path.read_text(encoding='utf-8-sig'))


def main():
    root = Path(__file__).resolve().parents[1]
    out = root/'outputs/99_临时测试/vplay-0.1.1'
    live = read(out/'LIVE_PROFILE.json')
    edge = read(out/'EDGE_011_REPORT.json')
    log = (out/'FINAL-rust-check.log').read_text(encoding='utf-8-sig')
    count = sum(map(int, re.findall(r'test result: ok\. (\d+) passed', log)))
    assert count == 89 and 'test result: FAILED' not in log
    assert edge['functional_checks_passed'] and len(edge['checks']) == 23
    assert edge['board_review_status'] == 'ready_for_player_review'
    assert not edge['errors'] and not edge['external_requests']
    assert read(out/'LAUNCHER_SMOKE.json')['passed']
    for filename, expected in [('FINAL-python-tools.log', 16), ('FINAL-python-viewer.log', 10)]:
        text = (out/filename).read_text(encoding='utf-8-sig')
        assert f'Ran {expected} tests' in text and '\nOK' in text
    gate = read(out/'STRICT_GATE.json')
    assert gate['actual_exit_code'] == 1
    assert read(out/'strict-prefixes.json') == read(root/'outputs/90_历史版本/round3a-104/strict-prefixes.json')
    protected = []
    allowed = {'Cargo.toml', 'Cargo.lock', 'crates/junqi-sim/src/lib.rs', 'README.md',
               'QUESTIONS.md', 'docs/ROADMAP.md', 'docs/protocol.md'}
    with zipfile.ZipFile(root/'outputs/90_历史版本/junqi-offline-evidence-viewer-mvp.zip') as archive:
        for name in archive.namelist():
            if name in allowed or name.endswith('/'):
                continue
            data = (root/name).read_bytes()
            assert data == archive.read(name), name
            protected.append({'path': name, 'sha256': hashlib.sha256(data).hexdigest()})
    archive_count = 0
    for move in read(out/'输出归档计划.json')['moves']:
        for entry in move['files']:
            p = Path(move['destination'])/entry['relative'] if move['type'] == 'directory' else Path(move['destination'])
            assert hashlib.sha256(p.read_bytes()).hexdigest() == entry['sha256'], str(p)
            archive_count += 1
    key = lambda a, b: tuple(sorted((a, b)))
    rails = {key(a, b) for e in live['drawing']['rails'] for a, b in e['source_edges']}
    roads = {key(e['from'], e['to']) for e in live['drawing']['roads']}
    assert len(rails) == 104 and len(live['layout']['positions']) == 129
    nodes = {n['id']: n for n in live['source_board']['nodes']}
    review = read(root/'references/board-visual/P0-rear-rail-review.json')
    rows = []
    for group, enabled in [('disable', False), ('add', True)]:
        for item in review[group]:
            a, b = item['ids']
            row = {'ids': [a, b], 'coordinates': item['xy'], 'army': item['side'],
                   'original_source': item['original_source'],
                   'source_rail': any(e['to'] == b for e in nodes[a]['rails']),
                   'runtime_rail': key(a, b) in rails, 'runtime_road': key(a, b) in roads,
                   'movement_evidence': 'rear_rails::all_24_approved_connections_have_exact_attributes_and_all_roads_are_preserved; both directions',
                   'authorization': 'explicit user approval Q59; V-Play-only experimental profile'}
            row['attributes_passed'] = row['runtime_rail'] == enabled and row['runtime_road']
            assert row['attributes_passed']
            rows.append(row)
    (out/'24段连接核验.json').write_text(json.dumps(rows, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')
    report = {'version': '0.1.1', 'user_acceptance': 'pending', 'rust_passed': count,
              'python_tools_passed': 16, 'frozen_viewer_python_passed': 10,
              'edge': edge, 'strict_jgs_gate': gate,
              'internal_nodes': 145, 'visible_landing_positions': 129,
              'runtime_rail_segments': len(rails), 'visible_rail_chains': len(live['drawing']['rails']),
              'q59_individual_connections': len(rows), 'protected_original_files': protected,
              'archived_original_files_intact': archive_count, 'deleted_original_files': 0,
              'agent_visual_review': 'four armies / central nine / camps / four arcs / rear closures compared to user reference; final player judgment pending',
              'remaining_limits': ['manual open-information sandbox, not full QQ adjudication', 'unconfirmed rules remain experimental or stop atomically', 'formal JGS / AI / R3B / R3C remain blocked']}
    (out/'TEST_REPORT.json').write_text(json.dumps(report, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')
    print(json.dumps({k: report[k] for k in ['version', 'user_acceptance', 'rust_passed', 'runtime_rail_segments', 'visible_rail_chains', 'archived_original_files_intact']}, ensure_ascii=False))


if __name__ == '__main__':
    main()
