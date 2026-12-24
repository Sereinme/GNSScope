#!/usr/bin/env python3
r"""GPS-L5 archive, SQLite and export write-failure drills (#51).

Use Python 3.9+ as an unprivileged user. Example from the project root:

  cargo build --release --locked --offline -p gnsscope --bin gnsscope \
    -p gnss-core --example l5_replay --example l5_navigation
  python3 -B scripts/check-l5-write-failures.py --out target/faults-1 \
    --gnsscope target/release/gnsscope

The output must be new and below this project's target/. Each case creates its
own library and isolated home. Only small, verified macOS disk images are
filled. No privileges, user library, live input, system dialogs or clicks are
needed. If image ownership cannot be verified, inspect the case's cleanup.json
and hdiutil info -plist before intervening. Logs, trees, snapshots and SHA-256
evidence stay under --out. EFBIG is a separate child file-size limit.
By default --gnsscope uses a two-second prefix from l5_navigation static.
Supply --iq to use a short synthetic signed Int8 L5 fixture instead. Without
--gnsscope only archive checks run. Exit 1 means a check failed. A successful
subset has passed=true, complete=false in summary.json.
"""

import argparse
import errno
import hashlib
import json
import os
import plistlib
import re
import runpy
import shutil
import signal
import sqlite3
import stat
import subprocess
import sys
import time
import traceback
from contextlib import ExitStack, closing, contextmanager, nullcontext
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HDIUTIL = Path('/usr/bin/hdiutil')
MIB = 1 << 20
SECONDS = 2
QA = runpy.run_path(str(ROOT / 'scripts/check-l5-workbench.py'))
check, save, sha = QA['check'], QA['save'], QA['sha']
wait, dialog, shot = QA['wait'], QA['dialog'], QA['shot']
labels, screen = QA['labels'], QA['screen']
FORMATS = ('csv', 'json', 'svg', 'pdf', 'png')
REPLAY = [wait('replay-view-1'), wait('l2c-diagnostics'), 'l2c-last']


def new_output(path):
    """Never adopt an existing directory or follow an output symlink."""
    path = path.absolute()
    target = ROOT / 'target'
    check(target in path.parents and '..' not in path.parts, 'choose a fresh directory below target/')
    check(path.resolve() == path, 'refusing a symlink in the output path')
    path.mkdir(mode=0o700, parents=True, exist_ok=False)
    return path


def fingerprint(path):
    return dict(bytes=path.stat().st_size, sha256=sha(path))


def files(root):
    return {str(p.relative_to(root)): fingerprint(p) for p in sorted(root.rglob('*')) if p.is_file()}


def allocated(entries, block):
    return sum(((v['bytes'] + block - 1) // block) * block for v in entries.values())


@contextmanager
def readonly(root, path):
    check(root in path.resolve().parents and not path.is_symlink(), 'unexpected permission target')
    mode = path.stat().st_mode & 0o7777
    try:
        path.chmod(mode & ~0o222)
        yield
    finally:
        path.chmod(mode)


def free_bytes(fd):
    st = os.fstatvfs(fd)
    return st.f_bavail * st.f_frsize


class DiskImage:
    """A fixed-size private image. Hold the mount open until all retries finish."""

    def __init__(self, root, size=4, *, filesystem='HFS+'):
        check((filesystem, size) in (('HFS+', 4), ('HFS+', 16), ('ExFAT', 32)),
              'unsupported disk image')
        self.root, self.size = root, size
        self.filesystem = filesystem
        self.img, self.mnt = root / 'volume.dmg', root / 'volume'
        self.fd = self.disk = self.pid = self.image_stat = self.mount_stat = None

    def command(self, name, *args):
        with (self.root / (name + '.log')).open('xb') as log:
            result = subprocess.run([HDIUTIL, *args], cwd=self.root, stdout=subprocess.PIPE,
                                    stderr=log, timeout=90, check=False)
        with (self.root / (name + '.out')).open('xb') as out:
            out.write(result.stdout)
        return result

    def attached_disk(self):
        # The attach process may time out after the OS has attached the disk,
        # even before any volume is mounted. Never infer ownership from a path
        # being a mount point. Query again before *each* detach, including force.
        info = subprocess.run([HDIUTIL, 'info', '-plist'], capture_output=True, check=True, timeout=20)
        images = plistlib.loads(info.stdout)['images']
        check(isinstance(images, list), 'invalid image inventory')
        matches = [i for i in images if i.get('image-path') == str(self.img)]
        if not matches:
            check(not self.mnt.is_mount(), f'unknown mount at {self.mnt}')
            check(self.pid is None or not any(i.get('hdid-pid') == self.pid for i in images),
                  'attachment lost its image path')
            return None
        check(self.image_stat is not None and len(matches) == 1, f'unknown attachment for {self.img}')
        image = matches[0]
        check(os.path.samestat(self.image_stat, self.img.lstat()), 'image was replaced')
        pid = image['hdid-pid']
        check(image['owner-uid'] == os.getuid() and pid > 0 and self.pid in (None, pid),
              'missing or changed attachment owner')
        entries = image['system-entities']
        disks = [e['dev-entry'] for e in entries if re.fullmatch(r'/dev/disk[0-9]+', e['dev-entry'])]
        check(len(disks) == 1 and self.disk in (None, disks[0]), 'missing or changed image device')
        disk = disks[0]
        check(stat.S_ISBLK(os.stat(disk).st_mode) and
              all(re.fullmatch(disk + r'(s[0-9]+)?', e['dev-entry']) for e in entries),
              'unexpected image device or partition')
        mounted = [e for e in entries if 'mount-point' in e]
        if mounted or self.mnt.is_mount():
            check(len(mounted) == 1 and mounted[0]['mount-point'] == str(self.mnt)
                  and self.mnt.is_mount() and not self.mnt.is_symlink(), 'unverified image mount')
            device = os.stat(mounted[0]['dev-entry']).st_rdev
            check(device == self.mnt.stat().st_dev == getattr(self, 'dev', device)
                  and device != self.root.stat().st_dev, 'image device mismatch')
        self.disk, self.pid = disk, pid
        return disk

    def __enter__(self):
        check(shutil.disk_usage(self.root).free >= (self.size + 64) * MIB,
              'insufficient host space for a bounded image and logs')
        check(not os.path.lexists(self.img), 'disk image already exists')
        # A still-attached image can outlive its original directory entry.
        self.attached_disk()
        try:
            self.mnt.mkdir()
            self.mount_stat = self.mnt.lstat()
            try:
                self.command('create', 'create', '-size', f'{self.size}m', '-fs', self.filesystem,
                             '-volname', 'GNSScopeQA', '-o', self.img, '-quiet').check_returncode()
            finally:
                if os.path.lexists(self.img):
                    created = self.img.lstat()
                    check(stat.S_ISREG(created.st_mode) and created.st_nlink == 1, 'unexpected image file')
                    self.image_stat = created
            check(self.image_stat is not None, 'no disk image created')
            attach = self.command('attach', 'attach', '-nobrowse', '-noautoopen', '-plist',
                                  '-mountpoint', self.mnt, self.img)
            attach.check_returncode()
            volumes = [e for e in plistlib.loads(attach.stdout)['system-entities'] if 'mount-point' in e]
            kind = 'hfs' if self.filesystem == 'HFS+' else 'exfat'
            check(len(volumes) == 1 and volumes[0]['mount-point'] == str(self.mnt)
                  and volumes[0]['volume-kind'] == kind and self.mnt.is_mount(), 'wrong image mount')
            self.fd = os.open(self.mnt, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
            self.dev = os.fstat(self.fd).st_dev
            check(self.attached_disk() and os.stat(volumes[0]['dev-entry']).st_rdev == self.dev,
                  'attach result does not match the live disk image')
            fs = os.fstatvfs(self.fd)
            self.block = fs.f_frsize
            self.capacity = fs.f_blocks * self.block
            check(self.dev != self.root.stat().st_dev and self.dev == self.mnt.stat().st_dev
                  and 0 < self.capacity <= self.size * MIB, 'refusing to fill unverified filesystem')
            save(self.root / 'mount.json', dict(volume=volumes[0], device=self.dev,
                 parent_device=self.root.stat().st_dev, capacity=self.capacity, block=self.block))
            return self
        except BaseException:
            self.close()
            raise

    @contextmanager
    def reserve(self, remaining, audit):
        # Open exclusively relative to the verified volume descriptor. An
        # unmounted path can never redirect the filler to its parent filesystem.
        check(self.fd is not None and self.disk and self.mnt.is_mount() and self.mnt.stat().st_dev == self.dev
              and self.dev != self.root.stat().st_dev and os.fstat(self.fd).st_dev == self.dev,
              'mount changed')
        check(0 <= remaining < free_bytes(self.fd) and remaining % self.block == 0, 'invalid space budget')
        fd = os.open('reserve', os.O_CREAT | os.O_EXCL | os.O_WRONLY | os.O_NOFOLLOW,
                     0o600, dir_fd=self.fd)
        with os.fdopen(fd, 'wb', buffering=0) as f:
            check(os.fstat(fd).st_dev == self.dev, 'wrong filler device')
            # Unlink only our own open file. Closing it frees space even on error.
            os.unlink('reserve', dir_fd=self.fd)
            audit.update(target=remaining, initial_free=free_bytes(fd), block=self.block)
            block = bytes(self.block)
            for _ in range(self.capacity // self.block):
                if free_bytes(fd) <= remaining:
                    break
                check(f.write(block) == self.block, 'short reservation')
            audit.update(reserved=os.fstat(fd).st_size, free=free_bytes(fd))
            check(audit['free'] == remaining, f'wrong free space: {audit}')
            yield
            audit['after_fault'] = free_bytes(fd)
        audit['after_release'] = free_bytes(self.fd)

    def detach(self, notes):
        for name, flags in [('detach', ()), ('force-detach', ('-force',))]:
            disk = self.attached_disk()
            if disk is None:
                return
            try:
                self.command(name, 'detach', *flags, disk).check_returncode()
            except (OSError, subprocess.SubprocessError) as error:
                # Even a timeout can mean the device has already gone away.
                notes.append(f'{name}: {error}')
        check(self.attached_disk() is None, 'image device is still attached')

    def close(self):
        if self.mount_stat is None:
            return
        errors, notes = [], []

        def attempt(action, *args):
            try:
                action(*args)
                return True
            except Exception as error:
                errors.append(f'{action.__name__}: {error}')
                return False

        def remove(path, original, operation):
            if original is not None and os.path.lexists(path):
                check(not path.is_mount() and os.path.samestat(original, path.lstat()),
                      f'refusing to remove a mounted or replaced path: {path}')
                operation()

        if self.fd is not None:
            attempt(os.close, self.fd)
            self.fd = None
        detached = attempt(self.detach, notes)
        attempt(remove, self.mnt, self.mount_stat, self.mnt.rmdir)
        if detached and self.image_stat is None and os.path.lexists(self.img):
            errors.append('unverified image file retained')
        elif detached:
            attempt(remove, self.img, self.image_stat, self.img.unlink)
        audit = dict(image=self.img, mount=self.mnt, disk=self.disk, hdid_pid=self.pid, detached=detached,
                     notes=notes, errors=errors)
        attempt(save, self.root / 'cleanup.json', audit)
        if errors:
            raise RuntimeError(f'Image cleanup incomplete. Inspect hdiutil info -plist and {audit}')
        self.mount_stat = None

    def __exit__(self, *_):
        self.close()


def run_replay(binary, folder, name, archive, *args, limit=False):
    def restrict_file_size():
        import resource
        signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
        resource.setrlimit(resource.RLIMIT_FSIZE, (4096, 4096))

    path = folder / (name + '.log')
    with path.open('xb') as log:
        code = subprocess.run([binary, archive, *map(str, args)], cwd=folder, stdout=log,
                              stderr=subprocess.STDOUT, preexec_fn=restrict_file_size if limit else None,
                              env=dict(LC_ALL='C', TMPDIR=str(folder)), timeout=60).returncode
    return code, path.read_text(errors='replace')[-400:]


def verify(binary, folder, archive, name):
    code, log = run_replay(binary, folder, name, archive, '--verify')
    check(code == 0, f'{name}: verify failed {log}')


def headless(args, folder, stage, fault, baseline, audit):
    binary = args.l5_replay
    with ExitStack() as stack:
        if fault == 'ENOSPC':
            disk = stack.enter_context(DiskImage(folder))
            # HFS+ can retain metadata blocks after deleting a probe. Budget
            # each data file separately, including the last partially used block.
            payload = {k: baseline[k] for k in ('offsets', 'records')}
            remaining = allocated(payload, disk.block) if stage == 'marker' else 8 * disk.block
            parent = disk.mnt
            # Exercise first-use metadata allocation before imposing the limit.
            # Keep the probe for a readback on the same device after the fault.
            probe = parent / 'probe'
            code, log = run_replay(binary, folder, 'probe', probe, '--synthetic', SECONDS)
            check(code == 0, f'probe failed: {log}')
            audit['probe'] = files(probe)
        else:
            parent = folder / 'archives'
            parent.mkdir()
        # A late HFS+ metadata allocation can consume a block. Keep each
        # attempt and its evidence separate, never retry over an existing run.
        audit['attempts'] = []
        for i in range(4 if stage == 'marker' else 1):
            attempt = {}
            audit['attempts'].append(attempt)
            archive = parent / f'interrupted-{i}'
            inject = readonly(folder, parent) if fault == 'EACCES' else nullcontext()
            if fault == 'ENOSPC':
                inject = disk.reserve(remaining, attempt)
            with inject:
                code, log = run_replay(binary, folder, f'generate-{i}', archive, '--synthetic', SECONDS,
                                       limit=fault == 'EFBIG')
            before = files(archive)
            attempt.update(exit=code, log=log, files=before)
            if stage != 'marker' or code != 1 or 'code: 28,' not in log or 'complete' in before:
                break
            if all(before.get(k, {}).get('bytes') == v['bytes'] for k, v in payload.items()):
                break
            verify_code, _ = run_replay(binary, folder, f'early-{i}', archive, '--verify')
            check(verify_code == 1, 'early interruption accepted')
        audit.update(exit=code, log=log, files=before)
        check(code == 1 and f'code: {getattr(errno, fault)},' in log, f'expected {fault}: {log}')
        if fault == 'ENOSPC':
            verify(binary, folder, probe, 'probe-verify')
            check(files(probe) == audit['probe'], 'existing archive changed on full disk')
        if stage == 'marker':
            check(before.get('records') == baseline['records'] and
                  before.get('offsets', {}).get('bytes') == baseline['offsets']['bytes'],
                  f'data incomplete before seal: {before}')
            # create_new may reserve the name before a write fails. An empty
            # or interrupted marker must be rejected and must never be replaced.
            check(before.get('complete', {}).get('bytes', 0) < 48, 'full seal after failed write')
        elif fault == 'EACCES':
            check(not archive.exists(), 'created an archive in an unwritable directory')
        else:
            check(0 < before['records']['bytes'] < baseline['records']['bytes']
                  and 'complete' not in before, 'did not interrupt a records write')
        for name, flags in [('verify', ['--verify']), ('read', ['--samples', 0, QA['FS'] * SECONDS])]:
            code, log = run_replay(binary, folder, name, archive, *flags)
            audit[name] = dict(exit=code, log=log)
            check(code == 1 and 'Error:' in log, f'{name} did not reject interrupted archive')
        if archive.exists():
            code, log = run_replay(binary, folder, 'again', archive, '--synthetic', SECONDS)
            check(code == 1 and 'code: 17,' in log, f'expected AlreadyExists: {log}')
        retry = parent / 'retry'
        code, log = run_replay(binary, folder, 'retry', retry, '--synthetic', SECONDS)
        check(code == 0, f'retry failed: {log}')
        verify(binary, folder, retry, 'retry-verify')
        check(files(archive) == before and fingerprint(retry / 'records') == baseline['records'],
              'retry changed previous archive or produced different data')
        audit['retry'] = files(retry)


def inspect_db(db, copy):
    """Inspect a private copy including any uncheckpointed WAL after the app exits."""
    copy.mkdir()
    for suffix in ('', '-wal', '-shm'):
        source = db.with_name(db.name + suffix)
        if source.is_file():
            shutil.copyfile(source, copy / source.name)
    with closing(sqlite3.connect(copy / db.name)) as conn:
        conn.row_factory = sqlite3.Row
        check(conn.execute('PRAGMA integrity_check').fetchone()[0] == 'ok', 'SQLite integrity error')
        check(not conn.execute('PRAGMA foreign_key_check').fetchall(), 'dangling foreign key')
        rows = {r['id']: dict(r) for r in conn.execute('SELECT * FROM analysis_runs')}
        links = {r['run_id']: dict(r) for r in conn.execute('SELECT * FROM l5_run_archives')}
    hashes = {}
    for name, table in [('runs', rows), ('bindings', links)]:
        hashes[name] = {i: {k: hashlib.sha256((type(v).__name__ + '\0' + str(v)).encode()).hexdigest()
                            for k, v in row.items()} for i, row in table.items()}
    save(copy / 'columns.json', hashes)
    return rows, links


def drive(args, folder, db, actions, inject=None):
    folder.mkdir()
    home, tmp = folder / 'home', folder / 'tmp'
    home.mkdir()
    tmp.mkdir()
    env = dict(PATH='/usr/bin:/bin', LC_ALL='C', LANG='C', HOME=str(home), CFFIXED_USER_HOME=str(home),
               XDG_CONFIG_HOME=str(home / 'config'), XDG_DATA_HOME=str(home / 'data'),
               XDG_CACHE_HOME=str(home / 'cache'), TMPDIR=str(tmp), RAYON_NUM_THREADS='4',
               GNSSCOPE_RUNE_LIBRARY=str(db), RUNE_OPEN_INACTIVE='1', GNSSCOPE_SPLASH='0',
               GNSSCOPE_DESKTOP_TIMING='1')
    events, points = QA['timeline'](actions, True)
    save(folder / 'script.json', events)
    cmd = [str(args.gnsscope), '--size', '%dx%d' % QA['SIZE'], '--scale', '1', '--chrome',
           '--script', 'script.json', '--at', str(points['final']), '--tree', 'tree.json',
           '--snap', 'screen.png']
    if len(points) > 1:
        cmd += ['--tree-at', ','.join(map(str, list(points.values())[:-1]))]
    save(folder / 'command.json', dict(argv=cmd, env=env, points=points))
    started = time.monotonic()
    with (folder / 'native.log').open('xb') as log, subprocess.Popen(
            cmd, cwd=folder, env=env, stdout=log, stderr=log) as proc:
        try:
            if inject is not None:
                inject(proc, started + args.timeout)
            code = proc.wait(timeout=max(0, args.timeout - (time.monotonic() - started)))
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
    save(folder / 'result.json', dict(exit=code, seconds=round(time.monotonic() - started, 3)))
    check(code == 0, f'{folder.name} failed ({code}), see {folder}/native.log')
    trees = {}
    for i, key in enumerate(points):
        path = folder / ('tree.json' if key == 'final' else f'tree.{i}.json')
        trees[key] = json.loads(path.read_text(encoding='utf-8'))
        check(trees[key]['viewport'] == list(QA['SIZE']), 'wrong viewport')
    return trees


def sealed(args, folder, sidecar, name):
    for stream, path in [('events', sidecar), ('epochs', sidecar / 'epochs')]:
        check((path / 'complete').read_bytes()[:8] == b'GNSL5V02', f'missing {stream} V02 seal')
        verify(args.l5_replay, folder, path, f'{name}-{stream}')


def bound_archive(args, folder, db, rows, links, rid):
    row = rows[rid]
    check(row['outcome'] == 'Complete' and row['samples'] * 2 == args.iq.stat().st_size,
          f'incomplete L5 run {rid}')
    data = json.loads(row['snapshot'])['l2c']
    link = links[rid]
    check(data['l5'] and link['archive_id'] == str(data['archive_id']) and
          json.loads(link['seals']) == data['seals'] and
          all(link[k] == row[k] for k in ('source', 'settings', 'started_at')), 'wrong archive binding')
    sidecar = db.with_name(f'{db.name}.l5-{link["archive_id"]}')
    sealed(args, folder, sidecar, f'run-{rid}')
    return sidecar


def desktop_baseline(args, folder, audit):
    db = folder / 'library' / 'runs.sqlite3'
    db.parent.mkdir()
    dest = folder / 'epochs.csv'
    actions = QA['draft'](args.iq, 'l5') + [wait('record-1'), 'record-1', *REPLAY,
                                           'l2c-export', dialog(dest), wait('notice')]
    tree = drive(args, folder / 'create', db, actions)['final']
    rows, links = inspect_db(db, folder / 'inspect')
    check(set(rows) == set(links) == {1}, 'expected exactly one L5 run')
    sidecar = bound_archive(args, folder, db, rows, links, 1)
    check(labels(tree)['run-status'] == 'Replay · Complete' and
          labels(tree)['notice'].startswith('CSV saved') and dest.stat().st_size > 0,
          'missing L5 replay or export')
    audit.update(library=files(db.parent), csv=fingerprint(dest), archive=sidecar.name)
    return dict(db=db, rows=rows, links=links, sidecar=sidecar.name,
                files=files(sidecar), library=audit['library'], csv=audit['csv'])


def copy_db(base, root):
    folder = root / 'library'
    shutil.copytree(base['db'].parent, folder)
    check(files(folder) == base['library'], 'library copy mismatch')
    return folder / base['db'].name


def unchanged(base, db, rows, links):
    check(all(rows.get(k) == v for k, v in base['rows'].items()), 'an existing run changed')
    check(all(links.get(k) == v for k, v in base['links'].items()), 'an existing binding changed')
    check(files(db.parent / base['sidecar']) == base['files'], 'existing sidecar changed')


def replay_csv(args, folder, db, base):
    path = folder / 'replay.csv'
    actions = ['record-1', *REPLAY, 'l2c-export', dialog(path), wait('notice')]
    tree = drive(args, folder / 'replay', db, actions)['final']
    check(labels(tree)['run-status'] == 'Replay · Complete' and
          labels(tree)['notice'].startswith('CSV saved') and fingerprint(path) == base['csv'],
          'existing run no longer replays or exports identically')
    return fingerprint(path)


def new_archives(db, base):
    return [p for p in db.parent.glob(db.name + '.l5-*') if p.name != base['sidecar']]


def processing_fault(args, folder, base, stage, fault, audit):
    """Interrupt one live run, then restart, replay the old record and reprocess."""
    with ExitStack() as volume:
        disk = volume.enter_context(DiskImage(folder, 16)) if fault == 'ENOSPC' else None
        db = copy_db(base, disk.mnt if disk else folder)
        audit['before'] = files(db.parent)
        with ExitStack() as injection:
            # Keep WAL and SHM open across the permission change. Otherwise
            # startup itself can fail before any run is submitted.
            keeper = injection.enter_context(closing(sqlite3.connect(db)))
            keeper.execute('SELECT id FROM analysis_runs').fetchall()
            if stage == 'archive' and not disk:
                injection.enter_context(readonly(folder, db.parent))

            def started(proc, deadline):
                if stage == 'archive' and not disk:
                    return
                # The worker opens both streams before processing the first
                # sample. No raw IQ files or existing archives are modified.
                while time.monotonic() < deadline and proc.poll() is None:
                    new = new_archives(db, base)
                    if len(new) == 1 and (new[0] / 'epochs/records').exists():
                        break
                    time.sleep(.005)
                else:
                    raise ValueError('worker never opened both archive streams')
                sidecar = new[0]
                check(not (sidecar / 'epochs/complete').exists(), 'missed injection point')
                audit['at_injection'] = files(sidecar)
                if disk:
                    required = allocated(base['files'], disk.block)
                    target = {'archive': 8 * disk.block, 'marker': required - disk.block,
                              'db': required + 2 * disk.block}[stage]
                    used = sum(p.stat().st_blocks * 512 for p in sidecar.rglob('*') if p.is_file())
                    injection.enter_context(disk.reserve(target - used, audit))
                elif stage == 'marker':
                    injection.enter_context(readonly(folder, sidecar))
                else:
                    # Both sidecars already exist and remain writable. Deny
                    # new files beside SQLite as well as reopening it for writes.
                    injection.enter_context(readonly(folder, db.parent))
                    injection.enter_context(readonly(folder, db))
                    try:
                        with db.open('r+b'):
                            raise ValueError('SQLite file still writable')
                    except PermissionError as e:
                        check(e.errno == errno.EACCES, f'expected EACCES, got {e}')
                        audit['open_errno'] = e.errno

            # At this width the visible Configuration pane owns Run again.
            finish = 'l2c-export' if stage == 'db' else 'rerun'
            live_csv = folder / 'while-faulted.csv'
            actions = [*REPLAY, *QA['draft'](args.iq, 'l5'), wait(finish), shot('failure'),
                       'record-1', *REPLAY, 'l2c-export', dialog(live_csv), wait('notice')]
            trees = drive(args, folder / 'fault', db, actions, started)
            tree = trees['failure']
            audit['status'] = labels(tree).get('run-status')
            audit['notice'] = labels(tree).get('notice')
            audit['live_replay'] = fingerprint(live_csv)
            check(labels(trees['final']).get('run-status') == 'Replay · Complete' and
                  audit['live_replay'] == base['csv'], 'open run was unusable during fault')
            audit['timing'] = [s for s in (folder / 'fault/native.log').read_text().splitlines()
                               if 'stage=ui_final_callback' in s]
            audit['wal'] = files_for_db(db)
            if disk:
                audit['free_at_failure'] = free_bytes(disk.fd)
                check(audit['free_at_failure'] == 0, 'image still has free blocks')
        # Check the database AND the binding table after closing every writer.
        rows, links = inspect_db(db, folder / 'inspect-fault')
        audit['outcomes'] = {i: row['outcome'] for i, row in rows.items()}
        audit['bindings'] = sorted(links)
        unchanged(base, db, rows, links)
        check(links == base['links'], 'failed run acquired an archive binding')
        extra = new_archives(db, base)
        audit['orphans'] = {p.name: files(p) for p in extra}
        check(len(extra) == (0 if stage == 'archive' and not disk else 1), 'unexpected orphan count')
        if stage == 'db':
            check(rows == base['rows'] and 'record-2' not in labels(tree), 'failed save listed as complete')
            sealed(args, folder, extra[0], 'orphan')
            notice = (audit['notice'] or '').lower()
            check(notice.startswith('run was not saved:') and
                  any('result=save_error' in line for line in audit['timing']), 'missing save failure')
            # SQLite translates filesystem errors. Require its actual diagnosis,
            # and report it separately from the OS-level fault above.
            check(('database or disk is full' in notice if disk else 'readonly' in notice),
                  f'unexpected SQLite diagnosis: {notice}')
        else:
            expected = f'os error {getattr(errno, fault)}'
            check({'retry-analysis', 'rerun'} & screen(tree).keys() == {'rerun'},
                  'expected exactly one Run again action in Configuration')
            check(audit['status'] == 'Failed' and
                  any(expected in e.get('text', '') for e in tree['elements']), 'wrong processing error')
            check(set(rows) <= {1, 2}, 'unexpected records')
            if 2 in rows:
                check(rows[2]['outcome'] == 'Failed' and rows[2]['snapshot'] is None
                      and expected in rows[2]['message'], 'failure summary has a snapshot or wrong error')
            else:
                check(disk and any('result=save_error' in line for line in audit['timing']),
                      'missing failure summary without a save error')
            if extra:
                partial = files(extra[0])
                code, log = run_replay(args.l5_replay, folder, 'reject', extra[0], '--verify')
                check(code == 1 and 'Error:' in log, 'interrupted run was readable')
                if stage == 'marker':
                    verify(args.l5_replay, folder, extra[0] / 'epochs', 'epochs-verify')
                    check(partial['records'] == base['files']['records'] and
                          partial['offsets']['bytes'] == base['files']['offsets']['bytes'] and
                          partial.get('complete', {}).get('bytes', 0) < 48, 'missed final seal')
                else:
                    check('complete' not in partial and
                          0 < partial['records']['bytes'] < base['files']['records']['bytes'],
                          'missed records write')
        audit['replay'] = replay_csv(args, folder, db, base)
        rid = max(rows) + 1
        actions = QA['draft'](args.iq, 'l5') + [wait(f'record-{rid}'), f'record-{rid}',
                                               wait(f'replay-view-{rid}'), wait('l2c-diagnostics')]
        retry = drive(args, folder / 'retry', db, actions)['final']
        check(labels(retry)['run-status'] == 'Replay · Complete', 'retry did not complete')
        after, bindings = inspect_db(db, folder / 'inspect-retry')
        unchanged(base, db, after, bindings)
        check(set(after) == set(rows) | {rid} and set(bindings) == set(links) | {rid}
              and all(after[k] == v for k, v in rows.items()), 'retry changed prior runs')
        retry_path = bound_archive(args, folder, db, after, bindings, rid)
        check(retry_path not in extra and retry_path.name != base['sidecar'], 'reused an archive')
        check(audit['orphans'] == {p.name: files(p) for p in extra}, 'orphan changed on retry')
        audit.update(retry_id=rid, retry_archive=retry_path.name, retry_files=files(retry_path))


def files_for_db(db):
    return {p.name: fingerprint(p) for p in db.parent.glob(db.name + '*') if p.is_file()}


def export_actions(args, folder, db, kind):
    if kind == 'l5':
        return REPLAY
    if kind == 'figure':
        # A spectrum uses the regular figure CSV writer. Comparison CSV uses
        # the separate streaming writer, even though both use the same tray.
        actions = [*REPLAY, 'new-analysis', 'demo-observations', wait('record-2'),
                   'record-2', wait('replay-view-2')]
        drive(args, folder / 'demo', db, actions)
        return [wait('current-run-2'), 'view-iq', 'spectrum-export', wait('paper-csv')]
    enter = [wait('replay-view-2'), 'experiments-toggle', wait('experiments-search')]
    ready = wait('experiments-prn-0')
    actions = [*REPLAY, *QA['draft'](args.iq, 'l5'), wait('record-2'), 'record-2', *enter,
               'experiments-run-1', 'experiments-run-2', ready]
    elements = screen(drive(args, folder / 'pair', db, actions)['final'])
    key = 'experiments-plot-1-export'
    x, y, w, h = elements['experiments-scroll']['rect']
    scroll = dict(type='scroll', x=x + w / 2, y=y + h / 2, dy=y + .32 * h - elements[key]['rect'][1])
    return [*enter, ready, scroll, key, wait('paper-csv')]


def export(args, folder, db, actions, kind, dest):
    if kind == 'l5':
        tree = drive(args, folder, db, [*actions, 'l2c-export', dialog(dest), wait('notice')])['final']
        check(labels(tree).get('run-status') == 'Replay · Complete', 'lost selected L5 run')
        return labels(tree).get('notice') or ''
    events = [*actions, 'paper-' + dest.suffix[1:], dialog(dest), wait('paper-status')]
    tree = drive(args, folder, db, events)['final']
    return screen(tree)['paper-status']['help']


def export_seed(args, folder, base, kind, audit):
    db = copy_db(base, folder)
    actions = export_actions(args, folder, db, kind)
    expected = {}
    for ext in FORMATS if kind == 'figure' else ('csv',):
        dest = folder / f'baseline.{ext}'
        notice = export(args, folder / ext, db, actions, kind, dest)
        check(notice == ('CSV saved · ' if kind == 'l5' else 'Saved · ') + str(dest)
              and dest.stat().st_size > 0, f'baseline export failed: {notice}')
        expected[ext] = fingerprint(dest)
    if kind == 'l5':
        check(expected['csv'] == base['csv'], 'baseline CSV differs after restart')
    rows, links = inspect_db(db, folder / 'inspect')
    unchanged(base, db, rows, links)
    if kind == 'comparison':
        bound_archive(args, folder, db, rows, links, 2)
        text = (folder / 'baseline.csv').read_text()
        check(all(f'\n{i},GPS,GPS-L5,' in text for i in (1, 2)), 'missing comparison input')
    audit.update(library=files(db.parent), expected=expected)
    return dict(db=db, library=audit['library'], actions=actions, expected=expected,
                rows=rows, links=links, kind=kind)


def check_export_library(seed, db, folder):
    rows, links = inspect_db(db, folder)
    check(rows == seed['rows'] and links == seed['links'], 'export modified run or binding')
    for ident in links.values():
        name = db.name + '.l5-' + ident['archive_id']
        check(files(db.parent / name) == files(seed['db'].parent / name), 'sidecar changed on export')


def export_fault(args, folder, seed, ext, fault, audit):
    kind = seed['kind']
    db = copy_db(seed, folder)
    expected = seed['expected'][ext]
    with ExitStack() as stack:
        disk = stack.enter_context(DiskImage(folder)) if fault == 'ENOSPC' else None
        dest = (disk.mnt if disk else folder) / 'dest'
        dest.mkdir()
        target = dest / f'export.{ext}'
        target.write_bytes(b'previous export must survive\n')
        # Verify that cleanup is scoped to the temporary file of this export.
        neighbor = dest / '.gnsscope-unrelated.part'
        neighbor.write_bytes(b'owned by a different export\n')
        audit['before'] = files(dest)
        if disk:
            # JSON can fit in a single filesystem block. Leave up to three
            # blocks for larger exports to exercise partial writes as well.
            remaining = min(3, (expected['bytes'] - 1) // disk.block) * disk.block
            inject = disk.reserve(remaining, audit)
        else:
            inject = readonly(folder, dest)
        with inject:
            audit['notice'] = export(args, folder / 'fault', db, seed['actions'], kind, target)
            audit['after'] = files(dest)
            audit['leftovers'] = sorted(set(audit['after']) - set(audit['before']))
            if disk:
                shutil.copytree(dest, folder / 'on-failure')
        check_export_library(seed, db, folder / 'inspect-fault')
        # Even if the exporter leaked a partial file, collect retry evidence.
        # Never overwrite a changed sentinel when diagnosing target damage.
        check(all(audit['after'].get(k) == v for k, v in audit['before'].items()),
              'failed export changed the existing destination or unrelated file')
        audit['retry_notice'] = export(args, folder / 'retry', db, seed['actions'], kind, target)
        audit['retried'] = files(dest)
        check_export_library(seed, db, folder / 'inspect-retry')
        prefix = 'Could not save CSV' if kind == 'l5' else 'Export failed'
        check(audit['notice'].startswith(prefix) and f'os error {getattr(errno, fault)}' in audit['notice'],
              f'expected {fault} notice: {audit["notice"]}')
        check(audit['retry_notice'] == ('CSV saved · ' if kind == 'l5' else 'Saved · ') + str(target)
              and audit['retried'].get(target.name) == expected, 'retry differs from clean export')
        check(audit['retried'].get(neighbor.name) == audit['before'][neighbor.name], 'neighbor changed')
        check(not audit['leftovers'] and set(audit['retried']) == set(audit['before']),
              f'{kind} export left temporary files: {audit["leftovers"]}')


def synthetic_input(args, folder):
    # Stop the existing fixture generator exactly at an epoch boundary. This
    # keeps a 122,760,000-byte prefix without materializing the full 36 s file.
    import resource
    size = 2 * SECONDS * QA['FS']

    def limit():
        signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
        resource.setrlimit(resource.RLIMIT_FSIZE, (size, size))

    dest = folder / 'synthetic'
    cmd = [args.l5_replay.with_name('l5_navigation'), 'static', dest]
    with (folder / 'fixture.log').open('xb') as log:
        code = subprocess.run(cmd, env=dict(RAYON_NUM_THREADS='4', LC_ALL='C', TMPDIR=str(folder)),
                              cwd=folder, preexec_fn=limit, stdout=log, stderr=log, timeout=args.timeout).returncode
    path = dest / 'File_L5.dat'
    check(code == 1 and 'code: 27,' in (folder / 'fixture.log').read_text() and path.stat().st_size == size,
          'fixture generation did not stop at the requested file-size limit')
    return path


def run(args):
    out = args.out
    report = dict(argv=sys.argv, platform=sys.platform, python=sys.version, started=time.time(),
                  inputs={}, checks={}, failures={}, skipped={}, faults={}, evidence={}, integrity={})
    inputs = [args.l5_replay]
    if args.gnsscope:
        inputs.append(args.gnsscope)
        if not args.iq:
            inputs.append(args.l5_replay.with_name('l5_navigation'))
    original = {}
    libraries = {}
    have_disks = sys.platform == 'darwin' and HDIUTIL.is_file()
    faults = ('EACCES', 'ENOSPC')

    def integrity():
        for path, expected in original.items():
            check(fingerprint(path) == expected, f'input changed: {path}')
        for path, expected in libraries.items():
            check(files(path) == expected, f'baseline changed: {path}')

    def case(name, fn, *params, fault=None):
        if fault == 'ENOSPC' and not have_disks:
            report['skipped'][name] = 'requires macOS hdiutil'
            return
        check(shutil.disk_usage(out).free >= 256 * MIB, 'low space for isolated evidence')
        folder = out / name
        folder.mkdir()
        audit = report['evidence'][name] = {}
        try:
            result = fn(args, folder, *params, audit)
            report['checks'][name] = True
            return result
        except Exception:
            report['failures'][name] = traceback.format_exc()
            print(name, report['failures'][name], file=sys.stderr, flush=True)
        finally:
            if fault:
                report['faults'].setdefault(fault, []).append(name)
            save(folder / 'evidence.json', audit)
            integrity()
            report['integrity'][name] = True

    def archive_baseline(args, folder, audit):
        archive = folder / 'archive'
        code, log = run_replay(args.l5_replay, folder, 'generate', archive, '--synthetic', SECONDS)
        check(code == 0, f'baseline generation failed: {log}')
        verify(args.l5_replay, folder, archive, 'verify')
        code, log = run_replay(args.l5_replay, folder, 'read', archive, '--samples', 0, SECONDS * QA['FS'])
        check(code == 0 and log, 'baseline replay failed')
        audit['files'] = libraries[archive] = files(archive)
        check(set(audit['files']) == {'complete', 'offsets', 'records'}, 'unexpected archive layout')
        return audit['files']

    try:
        check(shutil.disk_usage(out).free >= 256 * MIB, 'low space for isolated evidence')
        for path in inputs:
            check(path.is_file() and os.access(path, os.X_OK), f'executable required: {path}')
            original[path] = fingerprint(path)
        if args.gnsscope:
            if not args.iq:
                args.iq = synthetic_input(args, out)
            check(args.iq.is_file() and 0 < args.iq.stat().st_size <= 2 * QA['FS'] * 60
                  and args.iq.stat().st_size % 2 == 0, 'expected at most 60 s of synthetic Int8 IQ')
            original[args.iq] = fingerprint(args.iq)
        report['inputs'] = {str(k): v for k, v in original.items()}
        baseline = case('baseline', archive_baseline)
        if baseline:
            for stage, fault in [('archive', 'EACCES'), ('archive', 'EFBIG'),
                                 ('archive', 'ENOSPC'), ('marker', 'ENOSPC')]:
                case(f'{stage}_{fault.lower()}', headless, stage, fault, baseline, fault=fault)
        if not args.gnsscope:
            report['skipped']['desktop'] = 'supply --gnsscope for live processing, SQLite and exports'
        else:
            base = case('desktop_baseline', desktop_baseline)
            if base:
                libraries[base['db'].parent] = base['library']
                for stage in ('archive', 'marker', 'db'):
                    for fault in faults:
                        case(f'desktop_{stage}_{fault.lower()}', processing_fault, base, stage, fault, fault=fault)
                for kind in ('l5', 'figure', 'comparison'):
                    seed = case(f'{kind}_baseline', export_seed, base, kind)
                    if seed:
                        libraries[seed['db'].parent] = seed['library']
                        for ext in seed['expected']:
                            for fault in faults:
                                case(f'{kind}_{ext}_{fault.lower()}', export_fault, seed, ext, fault, fault=fault)
        integrity()
    except BaseException:
        report['failures']['setup_or_integrity'] = traceback.format_exc()
        raise
    finally:
        report['finished'] = time.time()
        report['passed'] = bool(report['checks']) and not report['failures']
        report['complete'] = report['passed'] and not report['skipped']
        save(out / 'summary.json', report)
        print(out / 'summary.json', flush=True)
    return 0 if report['passed'] else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--out', required=True, type=Path, help='new directory under target/')
    parser.add_argument('--l5-replay', type=Path, default=ROOT / 'target/release/examples/l5_replay',
                        help='prebuilt l5_replay, with l5_navigation alongside for automatic synthetic IQ')
    parser.add_argument('--gnsscope', type=Path, help='prebuilt desktop executable')
    parser.add_argument('--iq', type=Path, help='optional short synthetic L5 Int8 IQ file, read only')
    parser.add_argument('--timeout', default=120., type=float, help='seconds per Rune launch')
    args = parser.parse_args()
    if os.name != 'posix' or os.geteuid() == 0:
        parser.error('run as an unprivileged POSIX user')
    if args.iq and not args.gnsscope:
        parser.error('--iq requires --gnsscope')
    if not 0 < args.timeout < float('inf'):
        parser.error('--timeout must be a finite positive number')
    for name in ('l5_replay', 'gnsscope', 'iq'):
        if getattr(args, name):
            setattr(args, name, getattr(args, name).resolve())
    try:
        args.out = new_output(args.out)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    # Unwind the active process, permissions, reservation and image on TERM.
    def terminate(signum, frame):
        raise SystemExit(128 + signum)

    signal.signal(signal.SIGTERM, terminate)
    return run(args)


if __name__ == '__main__':
    sys.exit(main())
