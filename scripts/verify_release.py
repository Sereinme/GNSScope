#!/usr/bin/env python3
"""Download and verify a stable GNSScope release using git and gh. Never runs the packages."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import re
import subprocess
import sys

from qa_common import ROOT, digest, manifest_version, new_output, require, save, valid_version

REPO = 'Sereinme/GNSScope'
URL = 'https://github.com/' + REPO
WORKFLOW = '.github/workflows/release.yml'
SUMS = 'SHA256SUMS'
SUFFIXES = ('macos-arm64.dmg', 'macos-x86_64.dmg', 'windows-x86_64-setup.exe',
            'windows-x86_64-portable.zip', 'linux-x86_64.deb', 'linux-x86_64.tar.gz')


def gh(*args, output=None):
    env = dict(os.environ, GH_HOST='github.com', GH_PROMPT_DISABLED='1', GH_NO_UPDATE_NOTIFIER='1')
    for attempt in range(2):
        try:
            if output is None:
                result = subprocess.run(['gh', *args], cwd=ROOT, env=env, capture_output=True, timeout=180)
            else:
                # Never append to a partial download or publish it under the package name.
                part = output.with_name(output.name + f'.{attempt}.part')
                with part.open('xb') as stream:
                    result = subprocess.run(['gh', *args], cwd=ROOT, env=env, stdout=stream,
                                            stderr=subprocess.PIPE, timeout=600)
        except subprocess.TimeoutExpired:
            if attempt:
                raise
        else:
            if not result.returncode:
                if output is None:
                    return json.loads(result.stdout)
                part.rename(output)
                return
            reason = result.stderr.decode(errors='replace').strip()
            if attempt or not re.search(r'timeout|timed out|connection reset|unexpected EOF|HTTP 5\d\d|TLS handshake',
                                        reason, re.I):
                raise RuntimeError(reason or f'gh exited {result.returncode}')
        print('Retrying', output.name if output else 'gh ' + args[0], flush=True)


def api(path):
    return gh('api', f'repos/{REPO}/{path}')


def stable_tag(tag):
    require(tag.startswith('v') and valid_version(tag[1:]) and '-' not in tag and '+' not in tag,
            f'Expected a stable vMAJOR.MINOR.PATCH tag, got {tag!r}')
    return tag


def verify_tag(tag, commit):
    # Anchor the check to a locally reviewed commit, independently of the release API.
    if not commit:
        commit = subprocess.check_output(['git', 'rev-parse', '--verify', f'refs/tags/{tag}^{{commit}}'],
                                         text=True, cwd=ROOT).strip()
    require(re.fullmatch('[a-f0-9]{40}', commit), 'Expected a full source commit ID')
    ref = api('git/ref/tags/' + tag)
    require(ref['ref'] == 'refs/tags/' + tag, 'Unexpected tag reference')
    obj = ref['object']
    if obj['type'] == 'tag':
        annotated = api('git/tags/' + obj['sha'])
        require(annotated['tag'] == tag and annotated['sha'] == obj['sha'], 'Unexpected annotated tag')
        obj = annotated['object']
    require(obj['type'] == 'commit' and obj['sha'] == commit, f'{tag} does not point at {commit}')
    return commit


def assets(release, tag):
    require(release['tag_name'] == tag and release['name'] == 'GNSScope ' + tag
            and release['published_at'] and not release['draft'] and not release['prerelease']
            and release['html_url'] == f'{URL}/releases/tag/{tag}', 'Unexpected release identity or status')
    expected = {f'GNSScope-{tag}-{suffix}' for suffix in SUFFIXES} | {SUMS}
    files = {a['name']: a for a in release['assets']}
    require(set(files) == expected and len(release['assets']) == len(expected),
            'Expected exactly six platform packages and SHA256SUMS')
    for name, item in files.items():
        require(item['state'] == 'uploaded' and item['size'] > 0
                and re.fullmatch('sha256:[0-9a-f]{64}', item.get('digest') or '')
                and item['browser_download_url'] == f'{URL}/releases/download/{tag}/{name}',
                f'Invalid asset metadata for {name}')
    return files


def check_file(path, item):
    require(path.is_file() and path.stat().st_size == item['size'], f'Wrong length for {path.name}')
    actual = digest(path)
    require('sha256:' + actual == item['digest'], f'GitHub digest mismatch for {path.name}')
    return actual


def check_sums(text, packages):
    found = {}
    for line in text.splitlines():
        entry = re.fullmatch(r'([a-f0-9]{64})  (\S+)', line)
        require(entry and entry[2] not in found, 'Malformed or duplicate SHA256SUMS entry')
        found[entry[2]] = entry[1]
    require(found == packages, 'SHA256SUMS does not match the downloaded package set')


def provenance(records, tag, commit, packages):
    ref = 'refs/tags/' + tag
    require(isinstance(records, list) and records, 'Missing verified attestation')
    invocations = set()
    for record in records:
        statement = record['verificationResult']['statement']
        require(statement['_type'] == 'https://in-toto.io/Statement/v1' and
                statement['predicateType'] == 'https://slsa.dev/provenance/v1', 'Unexpected provenance type')
        subjects = statement['subject']
        require(len(subjects) == len(packages) and
                {s['name']: s['digest']['sha256'] for s in subjects} == packages, 'Wrong attested package set')
        build = statement['predicate']['buildDefinition']
        workflow = build['externalParameters']['workflow']
        context = build['internalParameters']['github']
        require(workflow == dict(path=WORKFLOW, ref=ref, repository=URL)
                and context['event_name'] == 'push' and context['runner_environment'] == 'github-hosted',
                'Unexpected workflow, event or runner')
        require(any(d['uri'] == f'git+{URL}@{ref}' and d['digest'].get('gitCommit') == commit
                    for d in build['resolvedDependencies']), 'Attestation source mismatch')
        details = statement['predicate']['runDetails']
        require(details['builder']['id'] == f'{URL}/{WORKFLOW}@{ref}', 'Wrong builder identity')
        invocation = details['metadata']['invocationId']
        require(re.fullmatch(re.escape(URL) + r'/actions/runs/\d+/attempts/\d+', invocation),
                'Missing release workflow run')
        invocations.add(invocation)
    return sorted(invocations)


def verify(tag, commit, latest, out):
    commit = verify_tag(tag, commit)
    release = api('releases/tags/' + tag)
    files = assets(release, tag)
    save(out / 'release.json', release)
    downloads = out / 'downloads'
    downloads.mkdir()
    proofs = out / 'attestations'
    proofs.mkdir()

    def download(name):
        path = downloads / name
        gh('api', f"repos/{REPO}/releases/assets/{files[name]['id']}", '-H', 'Accept: application/octet-stream',
           output=path)
        sha = check_file(path, files[name])
        print(f'Downloaded {name}', flush=True)
        return sha

    with ThreadPoolExecutor(max_workers=3) as pool:
        hashes = dict(zip(files, pool.map(download, files)))
    manifest = hashes.pop(SUMS)
    check_sums((downloads / SUMS).read_text(encoding='ascii'), hashes)

    def attest(name):
        records = gh('attestation', 'verify', str(downloads / name), '--repo', REPO,
                     '--signer-workflow', f'{REPO}/{WORKFLOW}', '--source-ref', 'refs/tags/' + tag,
                     '--source-digest', commit, '--deny-self-hosted-runners', '--format', 'json')
        runs = provenance(records, tag, commit, hashes)
        save(proofs / (name + '.json'), records)
        print(f'Verified {name}  {hashes[name]}', flush=True)
        return runs

    with ThreadPoolExecutor(max_workers=3) as pool:
        runs = list(pool.map(attest, hashes))
    require(all(run == runs[0] for run in runs), 'Inconsistent attestation runs')
    final = api('releases/latest' if latest else 'releases/tags/' + tag)
    current = assets(final, tag)
    require(final['id'] == release['id'] and all(
        (a['id'], a['digest'], a['size']) == (current[n]['id'], current[n]['digest'], current[n]['size'])
        for n, a in files.items()), 'Release changed during verification')
    verify_tag(tag, commit)
    return dict(commit=commit, release=release['html_url'], packages=hashes, manifest=manifest,
                verified_attestations=len(runs), workflow_runs=runs[0])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--tag', help='stable tag, defaults to the desktop manifest version with a v prefix')
    parser.add_argument('--commit', help='expected full source SHA if the local tag is unavailable')
    parser.add_argument('--require-latest', action='store_true', help='also require GitHub Latest to match')
    parser.add_argument('--out', type=Path, help='new directory under target/qa (default: generated)')
    args = parser.parse_args()
    try:
        tag = stable_tag(args.tag or 'v' + manifest_version())
        out = new_output(args.out, prefix='release-')
    except (ValueError, OSError) as error:
        parser.error(str(error))
    print(out, flush=True)
    report = dict(tag=tag, require_latest=args.require_latest, passed=False)
    try:
        report.update(verify(tag, args.commit, args.require_latest, out), passed=True)
    except (KeyError, TypeError, ValueError, RuntimeError, OSError, subprocess.SubprocessError) as error:
        report['error'] = str(error)
        print(f'Verification failed: {error}', file=sys.stderr)
    finally:
        save(out / 'summary.json', report)
    return 0 if report['passed'] else 1


if __name__ == '__main__':
    sys.exit(main())
