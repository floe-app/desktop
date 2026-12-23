"""Recover a failed push when GitHub never assigned the Apple silicon runner."""

import json
import os
import re
import subprocess
import time
from pathlib import Path

# Space out requests during capacity shortages. Manual attempts count towards the cap.
DELAYS_MINUTES = (2, 5, 10, 20)
NOT_ACQUIRED = 'The job was not acquired by Runner of type hosted even after multiple attempts'


def api(path, method='GET'):
    endpoint = f'repos/{os.environ["GITHUB_REPOSITORY"]}/{path}'
    output = subprocess.check_output(['gh', 'api', '--method', method, endpoint])
    if method == 'GET':
        return json.loads(output)


def target(run):
    if run['event'] != 'push' or run['status'] != 'completed' or run['conclusion'] != 'failure':
        return None
    ref = run['head_branch']
    if run['path'] == '.github/workflows/ci.yml' and ref == 'main':
        return 'heads/main', 'Build and test (macOS arm64)'
    if run['path'] == '.github/workflows/release.yml' and re.fullmatch(
        r'v\d+\.\d+\.\d+(?:-[\w.-]+)?', ref or ''
    ):
        return f'tags/{ref}', 'Package / Package (macOS arm64)'
    return None


def candidate(run, name):
    path = f'actions/runs/{run["id"]}/attempts/{run["run_attempt"]}/jobs?per_page=100'
    page = api(path)
    # Fail closed on an incomplete list or any other failing job.
    jobs = page['jobs']
    if not jobs or len(jobs) != page['total_count']:
        return None
    failed = [j for j in jobs if j['conclusion'] not in ('success', 'skipped')]
    if len(failed) != 1:
        return None
    job = failed[0]
    # Older tags have a direct matrix job. New ones call a per-platform workflow.
    names = {name}
    if run['path'] == '.github/workflows/release.yml':
        names.add(f'{name} / Build and check')
    if not (
        job['name'] in names
        and job['labels'] == ['macos-15']
        and job['conclusion'] == 'cancelled'
        and job['runner_id'] == 0
        and job['runner_name'] == ''
        and job['steps'] == []
    ):
        return None
    annotations = api(f'check-runs/{job["id"]}/annotations')
    if any(a['annotation_level'] == 'failure' and a['message'] == NOT_ACQUIRED for a in annotations):
        return job['id']
    return None


def recover(run_id, attempt):
    path = f'actions/runs/{run_id}'
    while 1 <= attempt <= len(DELAYS_MINUTES):
        run = api(path)
        match = target(run)
        if not match or run['run_attempt'] != attempt:
            return
        ref, name = match
        job_id = candidate(run, name)
        if job_id is None:
            print('No isolated runner allocation failure. Leaving this run unchanged.')
            return
        delay = DELAYS_MINUTES[attempt - 1]
        print(f'No runner acquired for job {job_id}. Waiting {delay} minutes.')
        time.sleep(delay * 60)

        # Resolve annotated tags to commits and recheck for a manual retry during the delay.
        if api(f'commits/refs/{ref}')['sha'] != run['head_sha']:
            print('The ref moved. Not retrying the old commit.')
            return
        current = api(path)
        if current['run_attempt'] != attempt or target(current) != match:
            return
        print(f'Retrying job {job_id} and its dependants, attempt {attempt + 1}.')
        api(f'actions/jobs/{job_id}/rerun', method='POST')
        attempt += 1
        if attempt > len(DELAYS_MINUTES):
            print('Automatic retry limit reached. Check the final attempt in Actions.')
            return

        # Do not rely on GITHUB_TOKEN generating another workflow_run event. Allow
        # 35 minutes for runner allocation; a slow build keeps running independently.
        for _ in range(35):
            time.sleep(60)
            latest = api(path)
            if latest['run_attempt'] > attempt:
                return
            if latest['run_attempt'] == attempt and latest['status'] == 'completed':
                break
        else:
            print('Stopped watching. No jobs were cancelled.')
            return


if __name__ == '__main__':
    event = json.loads(Path(os.environ['GITHUB_EVENT_PATH']).read_text())
    source = event['workflow_run']
    recover(source['id'], source['run_attempt'])
