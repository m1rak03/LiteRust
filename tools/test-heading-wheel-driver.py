import importlib.util,json,unittest,queue
from contextlib import redirect_stderr
from io import StringIO
from unittest.mock import Mock,patch
from pathlib import Path
spec=importlib.util.spec_from_file_location('driver',Path(__file__).with_name('heading-wheel-driver.py'))
d=importlib.util.module_from_spec(spec);spec.loader.exec_module(d)
class Contract(unittest.TestCase):
    def test_owned_hosted_environment_and_strict_stage(self):
        env={'GITHUB_ACTIONS':'true','RUNNER_ENVIRONMENT':'github-hosted','RUNNER_OS':'Windows'}
        self.assertTrue(d.hosted(env,'win32'))
        self.assertFalse(d.hosted(env,'linux'))
        self.assertFalse(d.hosted(env|{'RUNNER_ENVIRONMENT':'self-hosted'},'win32'))
        valid={'stage':'left','pid':123,'root':1,'panes':[2,3],'foreign':4,'seconds':6}
        self.assertEqual(d.stage(json.dumps(valid),'left',123),valid)
        for patch in [{'pid':124},{'stage':'right'},{'panes':[2,2]},{'foreign':2},{'root':0},{'root':True},{'seconds':600},{'extra':'x'}]:
            with self.assertRaises(ValueError):d.stage(json.dumps(valid|patch),'left',123)
    def test_no_false_pass_for_missing_raw_or_foreign_owner(self):
        rec={'result':'left','raw':1,'rejected_raw':0,'foreign_window_wheels':0,'trusted':[1,0],'rejected_page':[0,0],'scroll_y':[120,0]}
        d.result(json.dumps(rec),'left')
        for patch in [{'raw':0},{'raw':2},{'scroll_y':[0,0]},{'trusted':[0,0]},{'trusted':[1,1]},{'scroll_y':[120,10]}]:
            with self.assertRaises(ValueError):d.result(json.dumps(rec|patch),'left')
        rec={'result':'foreign','raw':1,'rejected_raw':1,'foreign_window_wheels':1,'trusted':[1,1],'rejected_page':[0,0],'scroll_y':[120,120]}
        d.result(json.dumps(rec),'foreign')
        for patch in [{'rejected_raw':0},{'foreign_window_wheels':0},{'raw':0},{'extra':False}]:
            with self.assertRaises(ValueError):d.result(json.dumps(rec|patch),'foreign')
    def test_isolated_wheel_and_motion_without_tao_raw_is_distinct_and_never_passes(self):
        # Actual hosted #24 left receipt; no device/driver cause can be inferred.
        left={'result':'left','raw':0,'rejected_raw':0,'foreign_window_wheels':0,
              'trusted':[1,0],'rejected_page':[0,0],'scroll_y':[100,0]}
        for name,rec in [('left',left),('right',left|{'result':'right','trusted':[1,1],'scroll_y':[100,100]})]:
            with self.subTest(stage=name):
                with self.assertRaisesRegex(ValueError,rf'^{name}: isolated page counters match; no Tao raw wheel observed$'):
                    d.result(json.dumps(rec),name)
                for patch in [{'raw':1,'rejected_raw':1},{'scroll_y':[0,0]},{'trusted':[0,0]},{'raw':0,'rejected_raw':1},{'rejected_page':[1,0]}]:
                    with self.assertRaisesRegex(ValueError,'native/raw and page proof missing'):
                        d.result(json.dumps(rec|patch),name)
    def test_timeout_and_eof_are_categorical(self):
        proc=Mock();proc.poll.return_value=None
        lines=queue.Queue()
        with self.assertRaisesRegex(RuntimeError,'baseline.*timeout.*running'):
            d.expect(lines,proc,'baseline',timeout=0)
        proc.poll.return_value=2;lines.put(None)
        with self.assertRaisesRegex(RuntimeError,'left.*EOF.*2'):
            d.expect(lines,proc,'left',timeout=0)
        lines.put('x'*2049)
        with self.assertRaisesRegex(RuntimeError,'foreign.*oversize'):
            d.expect(lines,proc,'foreign',timeout=0)
    def test_cleanup_preserves_primary_and_cleanup_alone_blocks_success(self):
        cleanup=Mock(side_effect=PermissionError('locked'))
        stderr=StringIO()
        with redirect_stderr(stderr):
            with self.assertRaisesRegex(RuntimeError,'primary baseline timeout'):
                with d.preserve_primary(cleanup,'profile'):
                    raise RuntimeError('primary baseline timeout')
        cleanup.assert_called_once()
        self.assertIn('primary failure retained',stderr.getvalue())
        with self.assertRaises(PermissionError):
            with d.preserve_primary(cleanup,'profile'):pass
    def test_driver_timeout_cleans_only_allocated_fixture_never_dispatches_input(self):
        exe=Path('synthetic-fixture.exe')
        proc=Mock();proc.poll.return_value=None;proc.stdout=StringIO('')
        lines=Mock();lines.get.side_effect=queue.Empty;stderr=StringIO()
        class LockedTemp:
            def __enter__(self):return 'temporary-profile'
            def __exit__(self,*args):raise PermissionError('locked')
        with (patch.object(d,'hosted',return_value=True),patch.object(Path,'resolve',return_value=exe),
              patch.object(d.tempfile,'mkdtemp',return_value='temporary-profile'),
              patch.object(d.tempfile,'TemporaryDirectory',return_value=LockedTemp()),
              patch.object(d.subprocess,'Popen',return_value=proc),patch.object(d.queue,'Queue',return_value=lines),
              patch.object(d.threading,'Thread'),patch.object(d,'Desktop') as desktop,
              patch.object(d,'cleanup_profile',side_effect=PermissionError('locked'),create=True) as cleanup,
              redirect_stderr(stderr)):
            with self.assertRaisesRegex(RuntimeError,'baseline: timeout'):
                d.drive(exe)
        desktop.assert_not_called()
        lines.get.assert_called_once_with(timeout=35)
        proc.kill.assert_called_once();proc.wait.assert_called_once_with(timeout=10)
        self.assertTrue(proc.stdout.closed);cleanup.assert_called_once_with('temporary-profile')
        self.assertIn('primary failure retained',stderr.getvalue())
    def test_profile_cleanup_retries_only_exact_root_for_three_seconds(self):
        with (patch.object(d.shutil,'rmtree',side_effect=[PermissionError('locked'),None]) as remove,
              patch.object(d.time,'monotonic',side_effect=[10,11]),patch.object(d.time,'sleep') as pause,
              patch.object(Path,'exists',return_value=True)):
            d.cleanup_profile('temporary-profile')
        self.assertEqual([x.args for x in remove.call_args_list],[('temporary-profile',)]*2)
        pause.assert_called_once_with(.05)
        with (patch.object(d.shutil,'rmtree',side_effect=PermissionError('locked')) as remove,
              patch.object(d.time,'monotonic',side_effect=[10,13]),patch.object(d.time,'sleep') as pause,
              patch.object(Path,'exists',return_value=True)):
            with self.assertRaises(PermissionError):d.cleanup_profile('temporary-profile')
        remove.assert_called_once_with('temporary-profile');pause.assert_not_called()
if __name__=='__main__':unittest.main()
