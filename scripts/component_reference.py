"""Check B1I, L1CD, L1CP and L1CO against the pinned S1 reference offline."""
import argparse
import ast
import hashlib
import io
import subprocess
from pathlib import Path
from types import SimpleNamespace

import numpy as np

import qa_common as qa
import s1_reference


def generators():
    # Only execute allowlisted functions after verifying the complete source hash.
    env = dict(np=np, B1I={}, L1CD={}, L1CP={}, L1CO={}, L1C_L_SEQ=[], L1CA={}, L1CA_G1=[], L1CA_G2=[],
               sdr_func=SimpleNamespace(xor_bits=lambda n: bin(n).count('1') % 2))
    constants = set('CHIP BOC NH20 B1I_ph_sel L1CD_weil_idx L1CD_ins_idx L1CP_weil_idx L1CP_ins_idx '
                    'L1CO_S1_poly L1CO_S1_init L1CA_G2_delay'.split())
    names = set('LFSR rev_reg gen_code_B1I gen_code_B1I_G1 gen_code_B1I_G2 sec_code_B1I gen_code_L1CD '
                'gen_code_L1CP gen_code_L1CPD gen_legendre_seq mod_code mod_code_TMBOC sec_code_L1CP '
                'gen_code_L1CA gen_code_L1CA_G1 gen_code_L1CA_G2'.split())
    for node in ast.parse(s1_reference.read_reference()).body:
        if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name) and node.targets[0].id in constants:
            env[node.targets[0].id] = ast.literal_eval(node.value)
        if isinstance(node, ast.FunctionDef) and node.name in names:
            exec(compile(ast.Module([node], []), 'pocket.py', 'exec'), env)
    return env


def vectors(env):
    for kind, stride in [('L1CD', 2), ('L1CP', 12)]:
        for prn in range(1, 33):
            wave = env['gen_code_' + kind](prn)
            secondary = env['sec_code_L1CP'](prn) if kind == 'L1CP' else []
            yield 'GPS-' + kind, prn, (wave[::stride], wave, secondary)
    for prn in range(1, 64):
        wave = env['gen_code_B1I'](prn)
        secondary = env['sec_code_B1I'](prn)
        # PocketSDR represents no modulation by one positive sign.
        d1 = len(secondary) == 20
        qa.require(d1 or list(secondary) == [1], 'Unexpected B1I overlay')
        yield 'BDS-B1I-D1' if d1 else 'BDS-B1I-D2', prn, (wave, wave, secondary if d1 else [])


def verify(raw):
    source = io.BytesIO(raw)
    counts = {}
    for signal, prn, arrays in vectors(generators()):
        key = f'{signal} {prn}'
        header = source.readline().decode('ascii').strip()
        qa.require(header == key + ' ' + ' '.join(str(len(a)) for a in arrays), (key, header))
        row = counts.setdefault(signal, dict(channels=0, primary=0, waveform=0, secondary=0))
        row['channels'] += 1
        for name, expected in zip(('primary', 'waveform', 'secondary'), arrays):
            actual = np.frombuffer(source.read(len(expected)), dtype=np.int8)
            np.testing.assert_array_equal(actual, np.asarray(expected, dtype=np.int8), err_msg=f'{key} {name}')
            row[name] += len(actual)
    qa.require(not source.read(1), 'Unexpected data after C63')
    qa.require(sum(c['channels'] for c in counts.values()) == 127, 'Incomplete component roster')
    return counts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--blood', type=Path, help='Check the specified Blood workbench executable')
    args = parser.parse_args()
    out = qa.fresh_directory(args.out)
    command = ([args.blood.resolve(), '--component-codes'] if args.blood else
               ['cargo', 'run', '--offline', '--locked', '--quiet', '--release', '-p', 'gnss-core', '--example', 'component_codes'])
    raw = subprocess.check_output(command, cwd=qa.ROOT)
    counts = verify(raw)
    result = dict(passed=True, reference=s1_reference.COMMIT, sha256=s1_reference.SHA256,
                  dump_sha256=hashlib.sha256(raw).hexdigest(), compared=counts)
    if args.blood:
        result['blood_sha256'] = qa.digest(args.blood)
    qa.save(out / 'summary.json', result)
    print(counts)


if __name__ == '__main__':
    main()
