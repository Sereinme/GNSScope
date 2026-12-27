"""Shared inputs and evidence rules for GNSScope QA. Python 3.9+, standard library only."""
import hashlib
import json
import os
from pathlib import Path
import re
import tempfile

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / 'crates/gnsscope/Cargo.toml'
QA_ROOT = ROOT / 'target/qa'
# Baselines are immutable. A relocated fixture set mirrors target/ and data/.
FIXTURES = Path(os.environ.get('GNSSCOPE_QA_FIXTURES', ROOT)).resolve()
LEGACY = FIXTURES / 'target/rc070'
DEMO = FIXTURES / 'target/rc060/v05/seed.sqlite3'
L1 = FIXTURES / 'target/rc060/pass6/l1.sqlite3'
OBSERVATIONS = LEGACY / 'final/replay/export-candidate/observations.csv'
CM = LEGACY / 'signals/CM_28.csv'
MIXED = LEGACY / 'round3/dev-interaction/final/signal/v06/runs.sqlite3'
MIXED_SHA256 = 'a0680899258c54555970df6cc15537a2479a14fe300e6afec0585f8ea8cd17b7'
FOUR_RUN = LEGACY / 'round4/qa/round5-verified/runs.sqlite3'
FOUR_RUN_SHA256 = '2329bfbe7b4bfc4a687c24d1b8752bebc31c314bb9570a48176bd381eec53d16'
LABSAT = FIXTURES / 'data/labsat4'
LABSAT_L1_SHA256 = '62abc88b72299d633a75377330a7a3658fa84f327dd629220f49edabf27fe65b'
LABSAT_L1_INI_SHA256 = '3c7aca220ed190b73201f1f75ce216f787fb9fbbd096d4e8d5078cb30040a7c8'
FGI_B1I_BYTES = 1_595_736_064
FGI_B1I_PREFIX = 52_000_000
FGI_L1C_IQ = 'skydelL1band_290923.iq'
FGI_L1C_MAT = 'skydelL1band_290923_results.mat'
FGI_L1C = {
    FGI_L1C_IQ: (6_000_000_000, '9ddb42b183f27059b0e746dfaacc1588645c6b7fbd0a22a89eb30b2f1f96096a'),
    FGI_L1C_MAT: (129_917_803, '3888ad93fef43ee05e20fa055fee468ad5a0ffa3bd680af1538797e3af003faa'),
    'param_skydelL1band_290923.txt': (8_345, '7af0dcac5f256bb0c85d0dc39fb9af810e152aa27707648769d2313c0aee7631'),
}
CTTC = '2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN'


def cttc_iq():
    if os.environ.get('GNSSCOPE_CTTC_IQ'):
        return Path(os.environ['GNSSCOPE_CTTC_IQ']).resolve()
    path = Path(CTTC) / (CTTC + '.dat')
    canonical = FIXTURES / 'data' / path
    legacy = FIXTURES / 'target/rc060/verified/data' / path
    return legacy if not canonical.exists() and legacy.is_file() else canonical


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    sha = hashlib.sha256()
    with path.open('rb') as source:
        for block in iter(lambda: source.read(4 << 20), b''):
            sha.update(block)
    return sha.hexdigest()


def save(path, data):
    with path.open('x', encoding='utf-8') as f:
        json.dump(data, f, indent=2, ensure_ascii=False, allow_nan=False)
        f.write('\n')


def checkpointed(path):
    for db in {path, path.resolve()}:
        for suffix in ('-wal', '-journal'):
            sidecar = Path(str(db) + suffix)
            require(not sidecar.exists() or not sidecar.stat().st_size, f'Uncheckpointed library {sidecar}')


def four_run_digest(path):
    checkpointed(path)
    actual = digest(path)
    require(actual == FOUR_RUN_SHA256, f'Expected the four-run pre-project library, SHA-256 {FOUR_RUN_SHA256}')
    return actual


def replay_metadata(iq):
    """The desktop needs the matching INI to select Int8 and 10.23 Msps on drop."""
    ini = iq.with_suffix('.ini')
    require(ini.is_file() and digest(ini) == LABSAT_L1_INI_SHA256, f'Expected the LabSat 4 L1 C/A metadata: {ini}')
    return ini


def qa_path(path, *legacy_roots):
    """Allow only descendants of the QA tree or this check's original evidence root."""
    path = Path(path).absolute()
    require('..' not in path.parts and path.resolve() == path, f'Invalid or symlinked output path: {path}')
    require(any(root in path.parents for root in (QA_ROOT, *legacy_roots)),
            f'Choose a new directory below {QA_ROOT}')
    return path


def fresh_directory(path, *, allow_empty=False):
    """Standalone tools also accept CI runner temp directories outside the repository."""
    path = Path(path).absolute()
    require(not path.is_symlink(), f'Refusing a symlinked output directory: {path}')
    if QA_ROOT in path.parents:
        qa_path(path)
    path.mkdir(mode=0o700, parents=True, exist_ok=allow_empty)
    if allow_empty:
        require(not any(path.iterdir()), f'Output directory must be empty: {path}')
    return path.resolve()


def new_output(path, *legacy_roots, prefix='run-'):
    if path is None:
        qa_path(QA_ROOT / prefix)
        QA_ROOT.mkdir(parents=True, exist_ok=True)
        return Path(tempfile.mkdtemp(prefix=prefix, dir=QA_ROOT))
    return fresh_directory(qa_path(path, *legacy_roots))


# Cargo package versions support SemVer prerelease and build identifiers.
_NUM = r'(?:0|[1-9][0-9]*)'
_PRE = r'(?:0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*)'
_BUILD = r'[0-9A-Za-z-]+'
SEMVER = re.compile(rf'{_NUM}\.{_NUM}\.{_NUM}(?:-{_PRE}(?:\.{_PRE})*)?(?:\+{_BUILD}(?:\.{_BUILD})*)?')


class VersionError(ValueError):
    def __init__(self, key, message):
        super().__init__(message)
        self.key = key


def valid_version(value):
    return isinstance(value, str) and SEMVER.fullmatch(value) is not None


def legacy_update_controls(version):
    """0.8.3 and 0.8.4 exposed a separate installation switch."""
    return version.split('-', 1)[0].split('+', 1)[0] in ('0.8.3', '0.8.4')


def choice_surface(view, key):
    """Before 0.8.6 the button painted its own selection background."""
    return view.get(key + '-selection', view[key])


def manifest_version(path=MANIFEST):
    """Read a literal [package] version without requiring tomllib on Python 3.9."""
    path = Path(path)
    if not path.is_file():
        raise VersionError('version-missing:cargo-toml', f'Missing manifest {path}')
    section, values = None, []
    for number, raw in enumerate(path.read_text(encoding='utf-8').splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith('#'):
            continue
        if line.startswith('['):
            if not line.endswith(']'):
                raise VersionError('version-invalid:cargo-toml', f'Malformed section header at line {number}')
            section = line[1:-1].strip()
            continue
        if section != 'package':
            continue
        match = re.fullmatch(r'version\s*=\s*(.*)', line)
        if not match:
            continue
        rest = match.group(1).strip()
        quoted = re.fullmatch(r'"([^"\\]*)"\s*(?:#.*)?', rest) or re.fullmatch(r"'([^']*)'\s*(?:#.*)?", rest)
        if not quoted:
            raise VersionError('version-invalid:cargo-toml', f'Non-string or malformed version at line {number}: {line}')
        values.append(quoted.group(1))
    if not values:
        raise VersionError('version-missing:cargo-toml', 'No [package] version in manifest')
    if len(values) > 1:
        raise VersionError('version-invalid:cargo-toml', f'Duplicate [package] version entries: {values}')
    if not valid_version(values[0]):
        raise VersionError('version-invalid:cargo-toml', f'Invalid package version {values[0]!r}')
    return values[0]


def resolve_version(explicit, manifest=MANIFEST):
    if explicit is not None:
        if not valid_version(explicit):
            raise VersionError('version-invalid:expected', f'Invalid --expect-version value {explicit!r}')
        return explicit, 'explicit'
    return manifest_version(manifest), 'cargo-toml'
