"""Portable synthetic oracle/real HTTP tests. Never starts LiteRust or uses live profiles."""
import copy
import hashlib
import http.client
import itertools
import threading
import unittest

try:
    import perf_memory_fixture as f
    import perf_memory_validate as v
except ImportError:
    f = v = None


def synthetic():
    # Build inputs independently of the validator schedule and aggregation functions.
    plan = dict(schema=1, fixture=f.fingerprint(), scenario="synthetic",
                environment="e"*64, runtime="131.0.2903.86",
                builds={i:dict(sha256=c*64, commit=c*40, tree=d*40)
                        for i,c,d in [('A','a','c'),('B','b','d')]})
    runs, ledger = [], []
    for n,w,t in itertools.product([5,15,24], ['clean','protected'], ['cold','warm']):
        for b,order in enumerate(('AB','BA','BA','AB'),1):
            for arm in order:
                i=len(runs)+1; root=[101,10000+i]; child=[102,10000+i]
                k=f'{n}/{w}/{t}/{b}/{arm}'
                controls = (dict(visible=[1,2], anchor=True, audio_native=True,
                                 audio_advances=True, form='Тест № 4 🦊', reloads=0,
                                 wrong_sleeps=0) if w=='protected' else dict(visible=[1]))
                meta=dict(key=k, root=root, profile=f'{i:032x}', start_ms=i*200000,
                          end_ms=i*200000+100000, fixture=plan['fixture'],
                          environment=plan['environment'], runtime=plan['runtime'],
                          build=plan['builds'][arm], primed=t=='warm',
                          ready=list(range(1,n+1)), controls=controls)
                obs=[]; expected=[]
                for j in range(12):
                    tm=30000+j*5000
                    amount=(1<<54)+(arm=='B')*7 + (j>=6)
                    obs.append(dict(at=tm, rows=[[*root,root[1],amount,200],
                                                [*child,child[1],0,800]]))
                    expected.append(dict(at=tm, members=[root,child]))
                runs.append(dict(**meta,samples=obs))
                ledger.append(dict(key=k,root=root,profile=meta['profile'],samples=expected))
    return plan,runs,ledger


class Fixture(unittest.TestCase):
    def setUp(self):
        self.assertIsNotNone(f, 'missing owned fixture')

    def test_frozen_48_equal_sized_pages_and_one_shared_script(self):
        assets=f.assets()
        paths=[p for p in assets if p.endswith('.html')]
        self.assertEqual(len(paths),48)
        self.assertEqual(len({len(assets[p]) for p in paths}),1)
        self.assertEqual(len(set(assets)),49)
        self.assertEqual(f.fingerprint(),f.PINNED_SHA256)
        changed=dict(assets);changed[paths[0]]+=b'!'
        self.assertNotEqual(f.fingerprint(changed),f.fingerprint())

    def test_controls_only_on_explicit_owned_pages(self):
        assets=f.assets()
        self.assertEqual([p for p,b in assets.items() if p.endswith('.html') and b'<button' in b],
                         ['/protected/t03.html'])
        self.assertEqual([p for p,b in assets.items() if p.endswith('.html') and b'<textarea' in b],
                         ['/protected/t04.html'])
        script=assets['/fixture.js'].decode()
        self.assertIn("addEventListener('click'",script)
        self.assertIn('isTrusted',script)
        self.assertNotIn('fetch(',script)

    def test_real_loopback_allowlist_and_origin(self):
        with f.server() as s:
            thread=threading.Thread(target=s.serve_forever,kwargs={'poll_interval':.02},daemon=True)
            thread.start()
            try:
                for path,host,expected in [('/clean/t02.html',None,200),('/protected/t03.html',None,200),
                        ('/fixture.js',None,200),('/other',None,404),('/clean/t02.html?x',None,404),
                        ('/clean/t02.html','example.invalid',421)]:
                    c=http.client.HTTPConnection(*s.server_address,timeout=1)
                    c.request('GET',path,headers={'Host':host} if host else {})
                    r=c.getresponse();data=r.read();c.close()
                    self.assertEqual(r.status,expected)
                    if expected==200:
                        self.assertEqual(data,f.assets()[path]);self.assertIn("connect-src 'none'",r.headers['Content-Security-Policy'])
            finally:
                s.shutdown();thread.join()


class Oracle(unittest.TestCase):
    def setUp(self):
        self.assertIsNotNone(v, 'missing standalone evidence oracle')
        self.p,self.r,self.l=synthetic()

    def run_oracle(self):
        return v.evaluate(self.p,self.r,self.l)

    def test_exact_pairs_not_float_or_pooled_samples(self):
        result=self.run_oracle()
        self.assertEqual(result['complete_pairs'],48)
        self.assertEqual(result['starts'],96)
        self.assertEqual(len(result['cells']),12)
        self.assertEqual(result['runs'][0]['private_median_bytes'],str(1<<54)+'.5')
        self.assertEqual(result['runs'][0]['working_set_sum_median_bytes'],'1000')
        self.assertTrue(all(c['private_paired_delta_bytes']=='7' for c in result['cells']))
        self.assertFalse(result['windows_verification'])

    def test_coverage_never_turns_unknown_into_zero_or_partial(self):
        self.r[0]['samples'][4]['rows'].pop()
        result=self.run_oracle()
        self.assertIsNone(result['runs'][0]['private_median_bytes'])
        self.assertEqual(result['runs'][0]['complete_private_samples'],11)
        self.assertIsNone(result['cells'][0]['private_paired_delta_bytes'])
        self.assertEqual(result['complete_pairs'],47)

    def test_independent_inventory_and_root_are_required(self):
        for members in (None,[], [[102,10001]], [[101,10001],[102,10001],[103,10001]]):
            with self.subTest(members=members):
                self.l[0]['samples'][0]['members']=members
                self.assertIsNone(self.run_oracle()['runs'][0]['private_median_bytes'])

    def test_pid_reuse_foreign_pid_and_duplicates_invalidate(self):
        row=self.r[0]['samples'][0]['rows'][0]
        for newrow in ([101,10001,99999,0,100],[999,10001,10001,0,100],[102,10001,10001,0,100]):
            self.r[0]['samples'][0]['rows'][0]=newrow
            self.assertIsNone(self.run_oracle()['runs'][0]['private_median_bytes'])
        self.r[0]['samples'][0]['rows'][0]=row

    def test_null_metrics_independent_and_zero_is_real(self):
        for s in self.r[0]['samples']:
            for row in s['rows']:
                row[3],row[4]=0,None
        rr=self.run_oracle()['runs'][0]
        self.assertEqual(rr['private_median_bytes'],'0')
        self.assertIsNone(rr['working_set_sum_median_bytes'])

    def test_run_ordinal_and_independence(self):
        for mutate in (lambda r:r[1].update(profile=r[0]['profile']),
                       lambda r:r[1].update(root=r[0]['root']),
                       lambda r:r[1].update(start_ms=r[0]['start_ms']),
                       lambda r:r.reverse(),lambda r:r.pop()):
            p,r,l=synthetic();mutate(r)
            with self.assertRaises(ValueError):v.evaluate(p,r,l)

    def test_pin_build_environment_cache_fixture(self):
        for field,val in [('build',self.r[1]['build']),('runtime','wrong'),('fixture','a'*64),
                          ('environment','b'*64),('primed',True)]:
            with self.subTest(field=field):
                r=dict(self.r[0]);self.r[0][field]=val
                with self.assertRaises(ValueError):self.run_oracle()
                self.r[0]=r

    def test_bad_controls_never_count_as_savings(self):
        item=next(i for i in self.r if '/protected/' in i['key'])
        for field,val in [('visible',[1]),('form','stale'),('wrong_sleeps',1),('audio_advances',False)]:
            orig=item['controls'][field];item['controls'][field]=val
            result=self.run_oracle()
            self.assertEqual(result['complete_pairs'],47)
            item['controls'][field]=orig

    def test_all_documents_intervals_and_sample_counts(self):
        for mutate in (lambda r:r['ready'].pop(),lambda r:r['samples'].pop(),
                lambda r:r['samples'][2].update(at=35000),lambda r:r.update(end_ms=r['start_ms']+5)):
            p,r,l=synthetic();mutate(r[0])
            with self.assertRaises(ValueError):v.evaluate(p,r,l)

    def test_independent_ledger_cannot_be_joined_by_position_only(self):
        self.l[0]['root']=[999,123]
        with self.assertRaises(ValueError):self.run_oracle()


if __name__=='__main__':
    unittest.main(verbosity=2)
