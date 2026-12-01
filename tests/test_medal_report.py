import json
from pathlib import Path
import sys
import shutil
import uuid
import unittest
from unittest import mock
import contextlib
import io

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
from build_medal_report import medal_rows, medal_table, update_medal_tables, write_report, main, source_link


class MedalReportTests(unittest.TestCase):
    def test_medal_tally_counts_only_applicable_feature_and_eligible_performance_non_medals(self):
        players = [
            dict(id='foxide', name='Foxide', performance_gold=0,
                 performance_silver=0, performance_bronze=0),
            dict(id='other', name='Other', performance_gold=0,
                 performance_silver=0, performance_bronze=0),
        ]
        boards = {
            'windows': {
                'players': players,
                'features': [
                    dict(id='feature-win', applicable=['foxide', 'other'],
                         awards={'foxide': 'gold'}),
                    dict(id='feature-no-medal', applicable=['foxide', 'other'],
                         awards={'other': 'gold'}),
                ],
                'performance': [
                    dict(rankings=[
                        dict(player='foxide', medal=None),
                        dict(player='other', medal='gold'),
                    ]),
                    dict(rankings=[dict(player='other', medal='gold')]),
                ],
            },
            'macos': {
                'players': players,
                'features': [
                    dict(id='feature-win', applicable=['foxide', 'other'],
                         awards={'other': 'gold'}),
                ],
                'performance': [],
            },
        }

        overall = {row['id']: row for row in medal_rows(boards)}
        features = {row['id']: row for row in medal_rows(boards, 'features')}
        performance = {row['id']: row for row in medal_rows(boards, 'performance')}

        self.assertEqual(overall['foxide']['gold'], 1)
        self.assertEqual(overall['foxide']['no_medal'], 2)
        self.assertEqual(features['foxide']['no_medal'], 1)
        self.assertEqual(performance['foxide']['no_medal'], 1)
        self.assertIn('| Player | 🥇 | 🥈 | 🥉 | Non-medal | Total |', medal_table(list(overall.values())))

    def test_refreshes_existing_scoreboard_tables_without_rebuilding_measurements(self):
        player = dict(id='foxide', name='Foxide', feature_gold=0,
                      performance_gold=0, performance_silver=0,
                      performance_bronze=0)
        boards = {'windows': {
            'players': [player],
            'features': [dict(id='feature-1', applicable=['foxide'], awards={})],
            'performance': [],
        }}
        source = ('**Overall**\n\nold\n\n**Performance**\n\nold\n\n'
                  '**Features**\n\nold\n\n### Windows medals\n\nold\n\n'
                  'Documented feature support earns shared gold; unknown does not mean unsupported.')

        updated = update_medal_tables(source, boards)

        self.assertEqual(updated.count('| Player | 🥇 | 🥈 | 🥉 | Non-medal | Total |'), 4)
        self.assertEqual(updated.count('| Foxide | 0 | 0 | 0 | 1 | 0 |'), 3)
        self.assertIn('Non-medals count applicable feature events', updated)

    def test_report_links_cannot_execute_script_or_inject_markup(self):
        self.assertEqual(source_link('javascript:alert(1)', '<unsafe>'), '&lt;unsafe&gt;')

    def test_cli_turns_real_measurement_rows_into_separate_platform_medals(self):
        root = Path(__file__).resolve().parents[1]
        scratch = root / 'results/local'
        scratch.mkdir(parents=True, exist_ok=True)
        tmp = scratch / ('measured-report-' + uuid.uuid4().hex)
        tmp.mkdir()
        try:
            rows = [dict(player=p, value=value, event='cpu_avc1080', platform='windows', profile='host-fixture-scenario-settings', trial=i, verified=True, source='trial.json')
                    for p, value in [('mpv', 10), ('vlc', 20)] for i in range(3)]
            rows += [dict(player='mpv', value=0, event='cpu_avc1080', platform='linux', profile='different-host', trial=0, verified=False, source='failed.json')]
            data = tmp / 'measurements.json'
            data.write_text(json.dumps(rows), encoding='utf-8')
            output = tmp / 'report'
            with mock.patch.object(sys, 'argv', ['build_medal_report.py', '--measurements', str(data), '--output', str(output)]), contextlib.redirect_stdout(io.StringIO()):
                main()
            report = json.loads((output / 'medals.json').read_text('utf-8'))
            windows = {p['id']: p for p in report['boards']['windows']['players']}
            self.assertEqual(windows['mpv']['performance_gold'], 1)
            self.assertEqual(windows['vlc']['performance_silver'], 1)
            self.assertTrue(all(p['performance_gold'] == 0 for p in report['boards']['linux']['players']))
            self.assertIn('Insufficient comparable evidence', (output / 'report.html').read_text('utf-8'))
            self.assertTrue((output / 'features.json').is_file())
            with mock.patch.dict('os.environ', {'GITHUB_REPOSITORY': 'marksmayo/foxide', 'GITHUB_RUN_ID': '42', 'GITHUB_SHA': 'source-sha'}):
                write_report(json.loads((root / 'benchmarks/features.json').read_text('utf-8')),
                             json.loads((root / 'benchmarks/performance-events.json').read_text('utf-8')), rows, output)
            metadata = json.loads((output / 'medals.json').read_text('utf-8'))['provenance']
            self.assertEqual(metadata['run_url'], 'https://github.com/marksmayo/foxide/actions/runs/42')
            self.assertIn('actions/runs/42', (output / 'report.html').read_text('utf-8'))
        finally:
            self.assertEqual(tmp.resolve().parent, scratch.resolve())
            shutil.rmtree(tmp)

    def test_publishes_three_platform_graphs_and_preserves_manual_readme(self):
        root = Path(__file__).resolve().parents[1]
        catalog = json.loads((root / 'benchmarks/features.json').read_text('utf-8'))
        protocol = json.loads((root / 'benchmarks/performance-events.json').read_text('utf-8'))
        scratch = root / 'results/local'
        scratch.mkdir(parents=True, exist_ok=True)
        tmp = scratch / ('report-test-' + uuid.uuid4().hex)
        tmp.mkdir()
        try:
            output = tmp / 'scores'
            readme = tmp / 'README.md'
            readme.write_text('# Foxide\n\nManual introduction.\n', encoding='utf-8')
            write_report(catalog, protocol, [], output, readme)
            self.assertIn('Manual introduction.', readme.read_text('utf-8'))
            page = (output / 'report.html').read_text('utf-8')
            self.assertIn('Shared gold', page)
            self.assertIn('Pending measurement', page)
            self.assertEqual(page.count('<svg '), 3)  # Graphics remain in a shared HTML file.
            for platform in ['windows', 'macos', 'linux']:
                self.assertTrue((output / (platform + '.svg')).is_file())
                self.assertIn(platform + '.svg', readme.read_text('utf-8'))
            # Rebuilding replaces one generated region instead of duplicating it.
            write_report(catalog, protocol, [], output, readme)
            self.assertEqual(readme.read_text('utf-8').count('<!-- foxide-scores:start -->'), 1)
        finally:
            self.assertEqual(tmp.resolve().parent, scratch.resolve())
            shutil.rmtree(tmp)


if __name__ == '__main__':
    unittest.main()
