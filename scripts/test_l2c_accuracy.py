"""Run with Python 3.11+ and NumPy using python3 -B scripts/test_l2c_accuracy.py."""
import csv
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import numpy as np

import l2c_accuracy as a


class AccuracyTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        base = Path('target/rc070/round5/accuracy')
        base.mkdir(parents=True,exist_ok=True)
        cls.directory = Path(tempfile.mkdtemp(dir=base,prefix='tests-'))
        print('Synthetic fixtures:',cls.directory)

    def fixture(self,text):
        with tempfile.NamedTemporaryFile(mode='x',dir=self.directory,suffix='.csv',delete=False) as f:
            f.write(text)
            return Path(f.name)

    def trajectory(self,rows,gap=1):
        return a.Truth(self.fixture(','.join(a.TRUTH_FIELDS)+'\n'+rows),gap)

    def test_moving_cross_week_bias(self):
        track = self.trajectory('2435,604799.75,6378137,0,0\n2436,0.25,6378147,0,0\n',.5)
        rows = []
        for i,(week,t) in enumerate([(2435,604799.75),(2435,604799.875),(2436,0),(2436,.125),(2436,.25)]):
            status,x,gap = track.at(week,t)
            self.assertEqual(status,'exact' if i in (0,4) else 'interpolated')
            self.assertEqual(gap,0 if status=='exact' else .5)
            np.testing.assert_allclose(x,[6378137+2.5*i,0,0],rtol=0,atol=1e-9)
            errors = a.truth_error(np.array([6378149+2.5*i,3,-4]),x)
            self.assertEqual([errors['error_'+k+'_m'] for k in ('east','north','up','horizontal','3d')],[3,-4,12,5,13])
            rows.append(dict(status=status,tail=int(i==4),sample=i,**errors))
        s = a.truth_report(rows)
        self.assertEqual(s['interior']['errors']['error_horizontal_m']['p95'],5)
        self.assertEqual(s['tail']['errors']['error_3d_m']['p95'],13)
        self.assertEqual(s['all']['coverage'],1)

    def test_no_extrapolation_or_long_gap(self):
        track = self.trajectory('2435,1,6378137,0,0\n2435,3,6378137,20,0\n')
        rows = []
        for t,expected in [(0,'outside'),(1,'exact'),(2,'gap'),(3,'exact'),(4,'outside')]:
            status,x,_ = track.at(2435,t)
            self.assertEqual(status,expected)
            self.assertEqual(x is None,status!='exact')
            rows.append(dict(status=status,tail=int(t==4),sample=t))
        s = a.truth_report(rows)
        self.assertEqual(s['all']['coverage'],.4)
        self.assertEqual(s['tail']['matched'],0)
        self.assertEqual(s['tail']['errors'],{})

    def test_velocity_week_crossing_and_coverage(self):
        header = 'gps_week,gps_sow,x_m,y_m,z_m,vx_mps,vy_mps,vz_mps\n'
        track = a.Truth(self.fixture(header+
            '2435,604799.5,6378137,0,0,0,-2,4\n2436,.5,6378147,0,0,20,2,-4\n'
            '2436,1,6378157,0,0,,,\n2436,4,6378217,0,0,20,0,0\n'),1)
        ep = self.fixture('sample,status,'+header+
            '1,tracking,,,,,,,,\n2,fix,2435,604799.5,6378137,0,0,0,-2,4\n'
            '3,fix,2436,0,6378142,0,0,22,3,-4\n4,fix,2436,.5,6378147,0,0,,,\n'
            '5,fix,2436,.75,6378152,0,0,20,0,0\n6,fix,2436,1,6378157,0,0,20,0,0\n'
            '7,fix,2436,2,6378177,0,0,20,0,0\n8,fix,2436,4.000000001,6378217,0,0,20,0,0\n')
        rows,report = a.truth_epochs(ep,track)
        self.assertEqual([r['velocity_status'] for r in rows],['no_fix','exact','interpolated',
                         'missing_solution_velocity','missing_truth_velocity','missing_truth_velocity','gap','outside'])
        self.assertEqual(report['coverage']['matched'],5)
        self.assertEqual(report['errors']['error_3d_m']['max_abs'],0)
        self.assertEqual([rows[2]['truth_'+k] for k in a.VELOCITY_FIELDS],[10,0,0])
        self.assertEqual([rows[2]['velocity_error_'+k+'_mps'] for k in a.COMPONENTS],[12,3,-4,3,-4,12,5,13])
        v = report['velocity']
        self.assertEqual((v['solutions'],v['matched']),(6,2))
        self.assertEqual(v['fraction_of_epochs'],2/8)
        self.assertEqual(v['fraction_of_fixes'],2/7)
        self.assertEqual(v['fraction_of_velocity_solutions'],2/6)
        self.assertAlmostEqual(v['errors']['velocity_error_3d_mps']['rms'],13/np.sqrt(2))
        self.assertEqual(rows[6]['gap_s'],3)
        self.assertNotIn('velocity_error_3d_mps',rows[4])
        self.assertEqual(report['coverage']['missing_intervals'][-2],
                         dict(reason='gap',first_sample=7,last_sample=7,epochs=1))
        self.assertEqual(v['missing_intervals'][2],
                         dict(reason='missing_truth_velocity',first_sample=5,last_sample=6,epochs=2))

    def test_paired_uses_separate_intersections(self):
        def rows(samples,key,value):
            return [{'sample':s,'tail':int(s==4),key:value} for s in samples]
        before = dict(truth=rows([1,2,3],'error_3d_m',5),
                      truth_velocity=rows([1,2],'velocity_error_3d_mps',3))
        after = dict(truth=rows([2,3,4],'error_3d_m',4),
                     truth_velocity=rows([2,4],'velocity_error_3d_mps',5))
        paired = a.paired(before,after,self.directory/'paired')
        self.assertEqual(paired['truth_common_samples'],2)
        self.assertEqual(paired['truth_velocity_common_samples'],1)
        self.assertEqual(paired['truth']['interior']['metrics']['delta_error_3d_m']['mean'],-1)
        self.assertEqual(paired['truth_velocity']['interior']['metrics']['delta_velocity_error_3d_mps']['mean'],2)
        after['truth_velocity'] = []
        paired = a.paired(before,after,self.directory/'no-common-speed')
        self.assertEqual(paired['truth_velocity_common_samples'],0)
        self.assertNotIn('truth_velocity',paired)

    def test_optional_velocity_is_a_complete_vector(self):
        truth = self.trajectory('2435,1,6378137,0,0\n')
        header = 'sample,status,gps_week,gps_sow,x_m,y_m,z_m,vx_mps,vy_mps,vz_mps\n'
        fix = '1,fix,2435,1,6378137,0,0,0,0,0\n'
        _,report = a.truth_epochs(self.fixture(header+fix),truth)
        self.assertEqual(report['status'],'full')
        self.assertEqual(report['velocity']['reasons'],{'missing_truth_velocity':1})
        self.assertEqual(report['velocity']['errors'],{})
        for bad in [header+fix[:-2]+'\n',header+fix[:-2]+'nan\n',header+'1,tracking,,,,,,0,0,0\n',
                    header.replace(',vz_mps','')+fix[:-3]+'\n']:
            with self.subTest(bad=bad),self.assertRaises(ValueError):
                a.truth_epochs(self.fixture(bad),truth)
        for columns,values in [('vx_mps','1'),('vx_mps,vy_mps,vz_mps','1,,3'),('vx_mps,vy_mps,vz_mps','0,1,NaN')]:
            with self.subTest(columns=columns),self.assertRaises(ValueError):
                a.Truth(self.fixture('gps_week,gps_sow,x_m,y_m,z_m,'+columns+'\n2435,1,6378137,0,0,'+values+'\n'),1)

    def test_rune_velocity_counts_epochs_once_and_checks_each_prn(self):
        truth = a.Truth(self.fixture('gps_week,gps_sow,x_m,y_m,z_m,vx_mps,vy_mps,vz_mps\n'
                                     '2435,1,6378137,0,0,0,0,0\n'),1)
        header = 'signal,epoch,sample,status,gps_week,gps_sow,x_m,y_m,z_m,vx_mps,vy_mps,vz_mps,prn,used,n_sats\n'
        data = ''.join(f'GPS-L2C,1,1,fix,2435,1,6378137,0,0,0,3,4,{p},true,4\n' for p in range(1,5))
        _,report = a.truth_epochs(self.fixture(header+data),truth)
        self.assertEqual(report['velocity']['matched'],1)
        self.assertEqual(report['velocity']['errors']['velocity_error_3d_mps']['rms'],5)
        with self.assertRaises(ValueError):
            a.truth_epochs(self.fixture(header+data.replace(',3,4,',',2,4,',1)),truth)

    def test_bad_truth(self):
        for row in ('1,2.0,1,2,3','1,1.99,1,2,3','1,604800,1,2,3','2,-1,1,2,3',
                    '2,1,nan,1,2','2,1,1,inf,2','2,NaN,1,1,1','2.5,3,1,1,1','2,1,1,2,',
                    '2,1,1,2,3,4','-3,1,2,3,4','1,3,1,2,-inf'):
            with self.subTest(row=row),self.assertRaises(ValueError):
                self.trajectory('1,2,1,2,3\n'+row+'\n')
        for gap in (0,-1,float('nan'),float('inf')):
            with self.assertRaises(ValueError):
                self.trajectory('1,2,1,2,3\n',gap)
        with self.assertRaises(ValueError):
            a.Truth(self.fixture('week,t,x,y,z\n2435,1,1,2,3\n'),1)

    def test_comparison_rejects_missing_duplicate_wrong_sv_and_nan(self):
        header = 'sample,sv,code\n'
        valid = '1,G03,3\n2,G03,4\n'
        path = self.fixture(header+valid)
        for bad in ('1,G03,3\n',valid+valid,valid.replace('G03','G10'),valid.replace(',4',',NaN'),valid.replace('2,G03','3,G03')):
            with self.subTest(bad=bad),self.assertRaises(ValueError):
                a.verify_table(self.fixture(header+bad),path,('sample','sv'))

    def test_code_doppler_sign_clock_and_irregular_interval(self):
        from s4_reference import FS, RF
        from s4_reference_pvt import C
        dt = .25
        def row(k,t):
            return dict(code_m=1e7+(k+500)*t,iq_code_m=2e7+(k-10)*t,
                        hz=-k*RF/C,iq_hz=-k*RF/C)
        before,after = [[row(k,t) for k in range(8)] for t in (0,dt)]
        after[0]['code_m'] += 8
        rows = a.code_change(0,int(dt*FS),before,after)
        np.testing.assert_allclose([r['differential_m'] for r in rows],[7]+[-1]*7,atol=1e-10)
        np.testing.assert_allclose([r['iq_code_minus_doppler_m'] for r in rows],0,atol=1e-10)

    def test_vector_cancellation(self):
        x = np.array([6378137.,0,0])
        r = a.decompose(x,x,x+[0,3,4],x)
        self.assertEqual(r['weight_3d_m'],5)
        self.assertEqual(r['input_model_3d_m'],5)
        self.assertEqual(r['weight_east_m'],-3)
        self.assertEqual(r['total_3d_m'],0)
        self.assertEqual(r['closure_3d_m'],0)

    def test_standalone_cli_synthetic(self):
        # Isolated Python removes scripts/ from sys.path, including all S4 modules.
        truth = self.fixture('sample,gps_week,gps_sow,x_m,y_m,z_m,vx_mps,vy_mps,vz_mps\n'
                             '0,2435,604799.5,6378137,0,0,10,0,0\n100,2436,.5,6378147,0,0,10,0,0\n')
        ep = self.fixture('sample,status,gps_week,gps_sow,x_m,y_m,z_m\n'
                          '1,tracking,,,,,\n50,fix,2436,0,6378154,3,-4\n'
                          '100,fix,2436,.50000000579,6378159,3,-4\n')
        out = self.directory/'isolated'
        command = [sys.executable,'-I','-B',str(Path(a.__file__).resolve()),'--truth-only',
                   '--epochs',str(ep),'--truth',str(truth),'--out',str(out)]
        subprocess.run(command,check=True,cwd=self.directory,capture_output=True)
        report = json.loads((out/'summary.json').read_text())
        self.assertEqual(report['coverage']['fraction_of_epochs'],1/3)
        self.assertEqual(report['coverage']['fraction_of_fixes'],.5)
        self.assertEqual(report['errors']['error_horizontal_m']['p95'],5)
        self.assertEqual(report['errors']['error_3d_m']['p95'],13)
        self.assertEqual(report['velocity']['matched'],0)
        self.assertIsNone(report['velocity']['fraction_of_velocity_solutions'])
        with (out/'truth.csv').open() as f:
            rows = list(csv.DictReader(f))
        self.assertEqual([r['status'] for r in rows],['no_fix','interpolated','outside'])
        self.assertEqual(rows[-1]['error_3d_m'],'')
        self.assertEqual(rows[1]['velocity_status'],'missing_solution_velocity')
        self.assertEqual(rows[1]['velocity_error_3d_mps'],'')
        self.assertNotEqual(subprocess.run(command,capture_output=True).returncode,0)

    def test_rune_grouping_and_inconsistency(self):
        truth = self.trajectory('2435,4,6378137,0,0\n')
        header = 'signal,epoch,sample,status,gps_week,gps_sow,x_m,y_m,z_m,n_sats,prn,used,clock_bias_s\n'
        first = 'GPS-L2C,1,5,tracking,,,,,,,,,\n'
        prefix = 'GPS-L2C,2,10,fix,2435,4,6378149,3,-4,4,'
        lines = [prefix+f'{i},true,0.01\n' for i in (3,10,25,26)]
        valid = header+first+''.join(lines)
        rows,report = a.truth_epochs(self.fixture(valid),truth)
        self.assertEqual(len(rows),2)
        self.assertEqual(report['coverage']['source_rows'],5)
        self.assertEqual(report['coverage']['matched'],1)
        self.assertEqual(report['errors']['error_3d_m']['p95'],13)
        for bad in [valid+lines[-1],valid+first,valid.replace('GPS-L2C','GPS-L1CA'),
                    valid.replace(',2,10,',',3,10,'),valid.replace(',2,10,',',2,11,',1),
                    valid.replace('6378149','6378148',1),valid.replace('0.01','0.02',1),
                    valid.replace('2435,4','2435,5',1),valid.replace('true','false',1)]:
            with self.subTest(bad=bad),self.assertRaises(ValueError):
                a.truth_epochs(self.fixture(bad),truth)

    def test_bad_core_epochs(self):
        truth = self.trajectory('2435,4,6378137,0,0\n')
        header = 'sample,status,gps_week,gps_sow,x_m,y_m,z_m\n'
        first = '2,fix,2435,4,6378137,0,0\n'
        for bad in [first,'1,fix,2435,5,6378137,0,0','3,fix,2435,4,6378137,0,0',
                    '3,fix,2435,3,6378137,0,0','3,fix,2435,5,0,0,0','3,fix,2435,5,nan,1,1',
                    '3,fix,2435,5,1,,1','3,tracking,2435,5,1,2,3','3,fix,,5,1,2,3',
                    '3,fix,2435,inf,1,2,3','-1,tracking,,,,,','3.1,tracking,,,,,','3,unknown,,,,,']:
            with self.subTest(bad=bad),self.assertRaises(ValueError):
                a.truth_epochs(self.fixture(header+first+bad),truth)

    def test_no_matches_fail_with_coverage(self):
        truth = self.fixture('gps_week,gps_sow,x_m,y_m,z_m\n2435,1,6378137,0,0\n')
        for status,line in [('no_overlap','10,fix,2435,2,6378137,0,0'),('no_fixes','10,cnav,,,,,')]:
            ep = self.fixture('sample,status,gps_week,gps_sow,x_m,y_m,z_m\n'+line+'\n')
            out = self.directory/status
            result = subprocess.run([sys.executable,'-B',a.__file__,'--truth-only','--epochs',ep,
                                     '--truth',truth,'--out',out],capture_output=True)
            self.assertEqual(result.returncode,1)
            report = json.loads((out/'summary.json').read_text())
            self.assertEqual(report['status'],status)
            self.assertEqual(report['coverage']['matched'],0)
            self.assertEqual(report['errors'],{})

    def test_bad_synthetic_truth_samples(self):
        header = 'sample,gps_week,gps_sow,x_m,y_m,z_m,vx_mps,vy_mps,vz_mps\n'
        for row in ['2,2435,2,1,2,3,0,0,0','1,2435,2,1,2,3,0,0,0','3,2435,2,1,2,3,0,inf,0']:
            with self.assertRaises(ValueError):
                a.Truth(self.fixture(header+'2,2435,1,1,2,3,0,0,0\n'+row),1)


if __name__=='__main__':
    unittest.main(verbosity=2)
