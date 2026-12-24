"""Build the offline L1 timing fixture from a local GPS-SDR-SIM checkout."""
import argparse
import array
import hashlib
from pathlib import Path
import shutil
import subprocess


# osqzss/gps-sdr-sim at 28ca29a6719475195e3aabd5930c4ed02d67190f.
SOURCES = {
    'gpssim.c': 'e1707b112d9f5291b06b95ab5af17e1b83c9399e35ccb968467db4f282437b24',
    'gpssim.h': '093c341c6045bbfacc70df20ef7dc0f1a63e88741606808b44fe7463f2862fe4',
    'circle.csv': '59788d336d695c50cc93fd1a249c333d373a7f03942666ca8bee23f89691d95b',
    'brdc0010.22n': '7db04513dd2d0e13c0ee20cb4eaa8f71e5a28ab58b65c9b5b789f86eeab436cd',
}


def instrument(source):
    # Limit the transmitter to five visible satellites. The receiver searches
    # every PRN. Log ranges before computeCodePhase advances the channel.
    visibility = 'if(checkSatVisibility(eph[sv], grx, xyz, 0.0, azel)==1)'
    update = 'computeCodePhase(&chan[i], rho, 0.1);'
    if source.count(visibility) != 1 or source.count(update) != 1:
        raise ValueError('Unexpected simulator source')
    source = source.replace(visibility, 'if((sv==4 || sv==12 || sv==17 || sv==22 || sv==23) && '
                            + visibility[3:])
    return source.replace(update, r'''fprintf(stdout,"%d,%d,%d,%.9f,%.9f,%.9f,%.9f\n",
                    iumd,chan[i].prn,grx.week,grx.sec,chan[i].rho0.range,rho.range,rho.azel[1]);
                ''' + update)


def pack(directory):
    with (directory/'five.dat').open('rb') as raw, (directory/'five.LS4').open('xb') as packed:
        while block := raw.read(4 << 20):
            words = array.array('Q', block)
            words.byteswap()
            words.tofile(packed)
    (directory/'five.ini').write_text('''#LS4 config file
[config]
OP_MODE=LS4
CHN=1
QUA=8
QUAN_A=8
SFT=16
SMP_OFFSET=0
BW_DIV_A=1
SMP=5000000
[channel A]
CFA=1575420000
BUF_SIZE_A=1729688
[notes]
Duration=299.900000 s
''')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('checkout', type=Path)
    parser.add_argument('out', type=Path, help='new directory, about 3 GB or 6 GB with --packed')
    parser.add_argument('--packed', action='store_true', help='also produce the .LS4 equivalence input')
    args = parser.parse_args()
    for name, expected in SOURCES.items():
        if hashlib.sha256((args.checkout/name).read_bytes()).hexdigest() != expected:
            parser.error(f'Unexpected source file {name}')
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    for name in ('gpssim.h', 'circle.csv', 'LICENSE'):
        shutil.copyfile(args.checkout/name, out/name)
    (out/'five.c').write_text(instrument((args.checkout/'gpssim.c').read_text()))
    subprocess.run(['cc', '-O3', 'five.c', '-lm', '-o', 'five'], cwd=out, check=True)
    with (out/'five.csv').open('x') as truth, (out/'five.log').open('x') as log:
        subprocess.run([str(out/'five'), '-e', str((args.checkout/'brdc0010.22n').resolve()),
                        '-u', 'circle.csv', '-s', '5000000', '-b', '8', '-d', '300', '-o', 'five.dat'],
                       stdout=truth, stderr=log, cwd=out, check=True)
    if (out/'five.dat').stat().st_size != 2_999_000_000 or len((out/'five.csv').read_text().splitlines()) != 14995:
        raise ValueError('Incomplete IQ or reference ranges')
    if args.packed:
        pack(out)
    print(out)


if __name__ == '__main__':
    main()
