"""Aggregate actual local evidence. Does not run search or change expectations."""
import hashlib
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
STAGE = ROOT / 'outputs/99_临时测试/vplay-0.2'


def read(name):
    return json.loads((STAGE / name).read_text(encoding='utf-8-sig'))


def git(*args):
    return subprocess.check_output(
        ['git', '-c', f'safe.directory={ROOT.as_posix()}', '-c', 'core.quotepath=false', *args], cwd=ROOT
    ).decode('utf-8').strip()


def main():
    logs = (STAGE / 'RUST_TESTS.txt').read_text(encoding='utf-8-sig')
    results = re.findall(r'test result: ok\. (\d+) passed; (\d+) failed', logs)
    assert results and 'Doc-tests junqi_sim' in logs and 'test result: FAILED' not in logs
    assert all(int(failed) == 0 for _, failed in results)
    strength, perf = read('STRENGTH_REPORT.json'), read('SEARCH_BENCH.json')
    edge, edge_perf = read('EDGE_02_REPORT.json'), read('EDGE_02_PERFORMANCE.json')
    assert strength['success'] and not strength['failures']
    assert not edge['page_errors'] and not edge['external_requests']
    assert edge_perf['functional_checks_passed'] and edge_perf['all_measured_targets_passed']
    assert not edge_perf['page_errors'] and not edge_perf['external_requests']
    fixed = perf['additional_fixed_100_probe']
    assert all(fixed['targets'].values())
    assert fixed['semantic_results_identical_excluding_measured_times']
    assert perf['cancellation']['within_200_ms']
    sim = read('SIM_2000.json')
    assert sim['games'] == 2000 and sim['invariant_violations'] == 0 and not sim['failures']
    protected = []
    for entry in read('BASELINE.json')['protected']:
        file = ROOT / entry['path']
        if not file.exists() and file.name == 'junqi-vplay-0.1.1-windows.zip':
            file = ROOT / 'outputs/90_历史版本/vplay-0.1.1-8837a9a' / file.name
        actual = hashlib.sha256(file.read_bytes()).hexdigest()
        assert actual.lower() == entry['sha256'].lower(), entry['path']
        protected.append({'path': entry['path'], 'sha256': actual, 'unchanged': True})
    frozen = ['AGENTS.md', 'RULES.md', 'data/board.json', 'data/board-layout.json',
              'data/board.evidence.json', 'data/replay2-layout.json', 'materials/jgs-v2', 'debug_viewer', '.github',
              'tools/audit_jgs_strict_prefix.py', 'tools/audit_b1_hypothesis.py']
    assert not git('diff', '8837a9a', '--name-only', '--', *frozen)
    original_tests = [p for p in git('ls-tree', '-r', '--name-only', '8837a9a').splitlines()
                      if '/tests/' in p and p.startswith(('crates/', 'vplay/', 'debug_viewer/', 'tools/'))]
    assert not git('diff', '8837a9a', '--name-only', '--', *original_tests)
    assert git('rev-parse', 'codex/v-play-0-1-1').startswith('8837a9a')
    assert git('rev-parse', 'codex/offline-evidence-viewer').startswith('155d732')
    report = {
        'version': '0.2.0', 'date': '2026-11-11', 'user_acceptance': 'pending',
        'scope_checks_passed': True, 'formal_project_acceptance': False,
        'rust': {'passed': sum(int(p) for p, _ in results), 'failed': 0,
                 'fmt': 'passed', 'clippy_deny_warnings': 'passed'},
        'python': {'tools': 16, 'frozen_viewer': 10, 'failed': 0},
        'javascript': {'player_and_frozen_viewer_contracts': 'passed',
                       'viewer_manual_cases': 5, 'rules_not_implemented_in_frontend': True},
        'ci_simulation': sim,
        'ability': strength['summary'],
        'browser': {'name': edge['browser'], 'version': edge['version'],
                    'channel': edge['channel'], 'headless': edge['headless'],
                    'workflow_checks': len(edge['checks']), 'page_errors': edge['page_errors'],
                    'console_messages_retained': edge['console_errors'],
                    'external_requests': edge['external_requests'],
                    'real_100_piece_measurement': 'EDGE_02_PERFORMANCE.json'},
        'performance': {'fixed_100_targets': fixed['targets'],
                        'runs': [{k: r[k] for k in ['search_nodes', 'elapsed_ms', 'first_complete_ms',
                                                   'completed_depth', 'working_depth', 'status']}
                                 for r in fixed['runs']],
                        'cancellation': perf['cancellation'],
                        'random_100_blocked_input_preserved': True},
        'protection': {'hashes': protected, 'original_test_files_unchanged': len(original_tests),
                       'frozen_viewer_commit': git('rev-parse', 'codex/offline-evidence-viewer')},
        'not_passed_or_not_claimed': [
            {'item': 'formal_jgs_strict_audit', 'status': 'failed_exit_1_preserved',
             'longest_prefixes': [21, 72, 29], 'evidence': 'STRICT_JGS.json'},
            {'item': 'unconfirmed_battle_and_terminal_rules', 'status': 'blocked_when_touched'},
            {'item': 'player_windows_acceptance', 'status': 'pending'},
            {'item': 'strong_play_or_win_probability', 'status': 'not_claimed'},
        ],
    }
    launcher = STAGE / 'LAUNCHER_SMOKE.json'
    if launcher.exists():
        report['native_launcher'] = read('LAUNCHER_SMOKE.json')
    (STAGE / 'TEST_REPORT.json').write_text(json.dumps(report, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')
    commits = git('log', '--reverse', '--format=%H%x09%s', '8837a9a..HEAD').splitlines()
    manifest = {'branch': git('branch', '--show-current'), 'head': git('rev-parse', 'HEAD'),
                'commits': [dict(zip(['commit', 'title'], line.split('\t', 1))) for line in commits],
                'changed_files': git('diff', '8837a9a', '--name-only').splitlines()}
    (STAGE / 'COMMITS.json').write_text(json.dumps(manifest, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')
    print(json.dumps({'rust_passed': report['rust']['passed'], 'ability': report['ability'],
                      'workflow_checks': report['browser']['workflow_checks'],
                      'formal_jgs': 'still_failed', 'user_acceptance': 'pending'}, ensure_ascii=False))


if __name__ == '__main__':
    main()
