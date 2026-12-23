import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'ci'))
import retry_macos as retry


class RetryMacOS(unittest.TestCase):
    def setUp(self):
        self.source: dict = {
            'id': 22,
            'event': 'push',
            'head_branch': 'v0.10.0',
            'head_sha': 'abc',
            'path': '.github/workflows/release.yml',
            'status': 'completed',
            'conclusion': 'failure',
            'run_attempt': 1,
        }
        self.job: dict = {
            'id': 33,
            'name': 'Package / Package (macOS arm64)',
            'labels': ['macos-15'],
            'conclusion': 'cancelled',
            'runner_id': 0,
            'runner_name': '',
            'steps': [],
        }
        self.jobs = [self.job, {'conclusion': 'success'}, {'conclusion': 'skipped'}]
        self.annotation = {'annotation_level': 'failure', 'message': retry.NOT_ACQUIRED}
        self.posts = []
        self.sha = 'abc'
        self.sleep = self.enterContext(patch.object(retry.time, 'sleep'))
        self.enterContext(patch.object(retry, 'api', side_effect=self.api))

    def api(self, path, method='GET'):
        attempt = self.source['run_attempt']
        if method == 'POST':
            self.posts.append(path)
            self.source['run_attempt'] += 1
            self.job['id'] += 1
        elif path == 'actions/runs/22':
            return self.source.copy()
        elif path == f'actions/runs/22/attempts/{attempt}/jobs?per_page=100':
            return {'total_count': len(self.jobs), 'jobs': self.jobs}
        elif path == f'check-runs/{self.job["id"]}/annotations':
            return [self.annotation]
        elif path in ('commits/refs/tags/v0.10.0', 'commits/refs/heads/main'):
            return {'sha': self.sha}
        else:
            self.fail(path)

    def test_repeated_allocation_failures_are_bounded_and_use_fresh_ids(self):
        retry.recover(22, 1)
        self.assertEqual(self.posts, [f'actions/jobs/{i}/rerun' for i in range(33, 37)])
        self.assertEqual(
            [call.args[0] for call in self.sleep.call_args_list], [120, 60, 300, 60, 600, 60, 1200]
        )
        retry.recover(22, 5)
        self.assertEqual(len(self.posts), 4)

    def test_retry_only_the_build_in_the_per_platform_release_workflow(self):
        self.job['name'] += ' / Build and check'
        self.source['run_attempt'] = 4
        retry.recover(22, 4)
        self.assertEqual(self.posts, ['actions/jobs/33/rerun'])
        self.job['name'] = 'Package / Package (macOS arm64) / Publish downloads'
        self.assertIsNone(retry.candidate(self.source, retry.target(self.source)[1]))

    def test_main_ci_stops_after_success(self):
        self.source.update(path='.github/workflows/ci.yml', head_branch='main')
        self.job['name'] = 'Build and test (macOS arm64)'

        def complete(seconds):
            if seconds == 60:
                self.source['conclusion'] = 'success'

        self.sleep.side_effect = complete
        retry.recover(22, 1)
        self.assertEqual(self.posts, ['actions/jobs/33/rerun'])

    def test_no_retry_for_unrelated_runs(self):
        for change in (
            {'event': 'pull_request'},
            {'conclusion': 'cancelled'},
            {'head_branch': 'main'},
            {'path': '.github/workflows/ci.yml'},
            {'status': 'in_progress'},
            {'path': 'other.yml'},
        ):
            with self.subTest(change=change):
                self.assertIsNone(retry.target(self.source | change))

    def test_no_retry_for_real_failures_or_unconfirmed_cancellations(self):
        for change in (
            {'steps': [{'name': 'Test'}]},
            {'runner_id': 1},
            {'runner_name': 'Mac'},
            {'conclusion': 'failure'},
            {'labels': ['macos-15-intel']},
            {'name': 'Other'},
        ):
            with self.subTest(change=change), patch.dict(self.job, change):
                retry.recover(22, 1)
        with patch.dict(self.annotation, message='Cancelled by user'):
            retry.recover(22, 1)
        self.jobs.append({'conclusion': 'failure'})
        retry.recover(22, 1)
        self.sleep.assert_not_called()
        self.assertEqual(self.posts, [])

    def test_moved_tag_or_manual_retry_during_delay(self):
        self.sha = 'def'
        retry.recover(22, 1)
        self.sha = 'abc'
        self.sleep.side_effect = lambda _: self.source.update(run_attempt=2)
        retry.recover(22, 1)
        self.assertEqual(self.posts, [])

    def test_slow_build_is_left_alone(self):
        def running(seconds):
            if seconds == 60:
                self.source['status'] = 'in_progress'

        self.sleep.side_effect = running
        retry.recover(22, 1)
        self.assertEqual(self.posts, ['actions/jobs/33/rerun'])
        self.assertEqual(self.sleep.call_count, 36)
