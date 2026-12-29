"""Portable admission/transport contract; never native input."""
from pathlib import Path
import importlib.util
import tempfile
import threading
import time
import unittest
from unittest.mock import Mock, patch
from contextlib import ExitStack, redirect_stderr
from io import StringIO
import urllib.error
import urllib.request

spec=importlib.util.spec_from_file_location('browser_pencil',Path(__file__).with_name('pencil-browser-driver.py'))
driver=importlib.util.module_from_spec(spec);spec.loader.exec_module(driver)

class Live:
    def poll(self):return None

class Transport(unittest.TestCase):
    def test_first_receipt_only_after_all_four_exact_owned_pixels(self):
        # Exercise the real drive entry up to the receipt. A valid DOM/owner
        # may precede desktop composition; don't stitch four transient passes.
        exe=Path('owned-browser.exe'); desktop=Mock(); process=Mock()
        blue=driver.draw.BLUE
        frames=[[0xffffff,blue,blue,blue],[blue,0,blue,blue],[blue]*4,[blue]*4]
        desktop.color.side_effect=[v for frame in frames for v in frame]
        desktop.page_stamp.return_value=('owned',)
        report=Mock()
        class AfterBaseline(Exception):pass
        report.step.side_effect=[('11','12','13'),AfterBaseline()]
        elapsed=[0.]
        with ExitStack() as stack:
            for obj,key,val in (
                (driver.base,'hosted',Mock(return_value=True)),
                (Path,'resolve',Mock(return_value=exe)),
                (driver,'server_for',Mock(return_value=(Mock(server_address=('127.0.0.1',1234)),Mock(),['pencil']))),
                (driver.tempfile,'mkdtemp',Mock(return_value='synthetic')),
                (driver.subprocess,'Popen',Mock(return_value=process)),
                (driver.threading,'Thread',Mock()),(driver,'Reports',Mock(return_value=report)),
                (driver,'BrowserDesktop',Mock(return_value=desktop)),
                (driver.base,'cleanup_profile',Mock()),(driver.base,'stop_process',Mock()),
                (driver.time,'monotonic',Mock(side_effect=lambda:elapsed[0])),
                (driver.time,'sleep',Mock(side_effect=lambda s:elapsed.__setitem__(0,elapsed[0]+s)))):
                stack.enter_context(patch.object(obj,key,val))
            receipt=stack.enter_context(patch.object(driver,'receipt'))
            stack.enter_context(redirect_stderr(StringIO()))
            with self.assertRaises(AfterBaseline):driver.drive(exe,'save')
        receipt.assert_called_once_with('synthetic','baseline')
        self.assertEqual([c.args for c in desktop.color.call_args_list],
                         [(p,'page') for p in [(92,112),(140,116),(202,154),(242,170)]]*4)
        self.assertEqual(elapsed[0],.05)
        desktop.send.assert_not_called()
        desktop.click_at.assert_not_called()
        desktop.drag.assert_not_called()

    def test_baseline_stops_on_expiry_drift_or_invalid_color_without_dispatch(self):
        for end,stamps,colors,expected in [
            (0,[('A',)],[],'deadline'),
            (40,[('A',),('B',)],[],'identity'),
            (40,[('A',)]*2,[0xffffffff],'invalid'),
            (40,[('A',)]*8,[driver.draw.BLUE]*4+[0]*4,'regressed')]:
            with self.subTest(expected=expected):
                desktop=Mock()
                desktop.page_stamp.side_effect=stamps
                desktop.color.side_effect=colors
                with (patch.object(driver.time,'monotonic',return_value=0),
                      patch.object(driver.time,'sleep') as sleep):
                    with self.assertRaisesRegex(RuntimeError,expected):
                        driver.wait_page_baseline(desktop,end)
                sleep.assert_not_called()
                desktop.send.assert_not_called()
                desktop.drag.assert_not_called()

    def test_stamp_tracks_real_helper_geometry_and_direct_page_hits(self):
        # No Win32 calls: exercise the geometry/identity logic with a synthetic
        # API. Merely hitting a toolbar under the same root is insufficient.
        d=object.__new__(driver.BrowserDesktop)
        d.root,d.parent,d.toolbar,d.focus,d.dpi,d.canvas=1,2,3,4,96,None
        d.guard=Mock(return_value=4);d.u=Mock()
        d.u.IsWindowVisible.return_value=True;d.u.GetDpiForWindow.return_value=96
        d.at=lambda xy,kind:driver.base.w.POINT(*xy)
        rects={1:(0,0,800,620),2:(0,80,800,600),3:(0,0,800,80)}
        def rect(hwnd,out):
            r=out._obj;r.left,r.top,r.right,r.bottom=rects[hwnd];return True
        d.u.GetWindowRect.side_effect=rect
        d.u.WindowFromPoint.return_value=14
        d.u.IsChild.side_effect=lambda hwnd,child:hwnd==2 and child in (14,15)
        d.u.GetAncestor.return_value=1
        original=d.page_stamp()
        d.u.WindowFromPoint.return_value=15
        self.assertNotEqual(original,d.page_stamp())
        d.u.WindowFromPoint.return_value=14
        rects[3]=(0,0,800,85)
        self.assertNotEqual(original,d.page_stamp())
        d.u.WindowFromPoint.return_value=3
        with self.assertRaisesRegex(RuntimeError,'exact page'):d.page_stamp()
        d.u.GetDpiForWindow.return_value=144
        with self.assertRaisesRegex(RuntimeError,'DPI'):d.page_stamp()
        d.u.SendInput.assert_not_called()

    def test_baseline_reports_only_fixed_color_categories_at_one_shared_deadline(self):
        blue=driver.draw.BLUE;desktop=Mock();desktop.page_stamp.return_value=('owner',)
        import itertools
        desktop.color.side_effect=itertools.cycle([0x211410,0xffffff,blue,0xbeefaa])
        for deadline,expected in ((40.,3.),(.04,.04)):
            elapsed=[0.]
            def pause(s):elapsed[0]+=s
            with (patch.object(driver.time,'monotonic',side_effect=lambda:elapsed[0]),
                  patch.object(driver.time,'sleep',side_effect=pause)):
                with self.assertRaisesRegex(RuntimeError,'host-background,white,blue,other') as exc:
                    driver.wait_page_baseline(desktop,deadline)
            self.assertNotIn('beefaa',str(exc.exception).lower())
            self.assertEqual(elapsed[0],expected)
        desktop.send.assert_not_called()

    def test_review_click_ack_precedes_any_digit_and_surplus_ack_fails(self):
        for records in ('PENCIL_CLICK\n', 'PENCIL_CLICK\nPENCIL_CLICK\n'):
            with self.subTest(records=records), tempfile.TemporaryDirectory() as root:
                p=Path(root)/'workflow.log';p.write_text('')
                report=driver.Reports(root,Live())
                d=Mock();d.parent=12;d.guard.return_value=12
                elapsed=[0.]
                def pause(s):
                    d.number.assert_not_called()
                    p.write_text(records);elapsed[0]+=s
                with (patch.object(driver.time,'monotonic',side_effect=lambda:elapsed[0]),
                      patch.object(driver.time,'sleep',side_effect=pause),
                      redirect_stderr(StringIO())):
                    if records.count('PENCIL_CLICK')==1:
                        driver.review_input(d,report,(92,112))
                        self.assertEqual([c.args[0] for c in d.number.call_args_list],list(b'8264'))
                    else:
                        with self.assertRaisesRegex(RuntimeError,'Unexpected.*phase'):driver.review_input(d,report,(92,112))
                        d.number.assert_not_called()
                d.click_at.assert_called_once_with((92,112),'page')

    def test_review_refuses_stale_ack_and_guard_loss_without_further_input(self):
        for scenario in ('stale','capture','focus','owner','wrong-page','final-guard','timeout','digit','duplicate','log-lost'):
            with self.subTest(scenario=scenario), tempfile.TemporaryDirectory() as root:
                p=Path(root)/'workflow.log'
                p.write_text('PENCIL_CLICK\n' if scenario=='stale' else '')
                report=driver.Reports(root,Live());d=Mock();d.parent=12;d.guard.return_value=12
                if scenario=='capture':
                    d.guard.side_effect=[12,RuntimeError('capture-active/bound-focus')]
                if scenario=='focus':
                    d.guard.side_effect=[12,RuntimeError('Native keyboard focus changed')]
                if scenario=='owner':
                    d.guard.side_effect=[12,RuntimeError('Lost exact visible foreground owner')]
                if scenario=='wrong-page':
                    d.guard.return_value=13;d.u.IsChild.return_value=False
                if scenario=='final-guard':
                    d.guard.side_effect=[12,12,12,RuntimeError('capture-active/bound-focus')]
                if scenario=='digit':
                    d.number.side_effect=[None,RuntimeError('capture-active/bound-focus')]
                if scenario=='duplicate':
                    d.number.side_effect=lambda vk:p.write_text('PENCIL_CLICK\nPENCIL_CLICK\n')
                if scenario=='log-lost':d.number.side_effect=lambda vk:p.unlink(missing_ok=True)
                elapsed=[0.]
                def pause(s):
                    if scenario in ('digit','duplicate','log-lost','final-guard'):p.write_text('PENCIL_CLICK\n')
                    elapsed[0]+=s
                stderr=StringIO()
                with (patch.object(driver.time,'monotonic',side_effect=lambda:elapsed[0]),
                      patch.object(driver.time,'sleep',side_effect=pause),redirect_stderr(stderr)):
                    with self.assertRaises(RuntimeError):driver.review_input(d,report,(92,112))
                if scenario=='stale':d.click_at.assert_not_called()
                else:d.click_at.assert_called_once()
                if scenario=='digit':
                    self.assertEqual([c.args[0] for c in d.number.call_args_list],list(b'82'))
                    self.assertIn('digit-2',stderr.getvalue())
                elif scenario in ('duplicate','log-lost'):self.assertEqual([c.args[0] for c in d.number.call_args_list],list(b'8'))
                else:d.number.assert_not_called()
                if scenario=='timeout':self.assertGreaterEqual(elapsed[0],3.)
                elif scenario in ('stale','capture','focus','owner','wrong-page'):self.assertEqual(elapsed[0],0.)

    def test_native_review_click_witness_requires_pristine_then_trusted_click(self):
        root=Path(__file__).resolve().parents[1]
        src=(root/'src/navigation_workflow_test/pencil.rs').read_text(encoding='utf-8')
        review=src.split('            Step::Review => {',1)[1].split('            Step::Revoked => {',1)[0]
        self.assertIn('dataset.digits!==undefined',review)
        self.assertIn('dataset.click===undefined',review)
        self.assertIn("dataset.click==='yes'",review)
        self.assertIn('(3, Some("empty"))',review)
        self.assertIn('(4, Some("clicked"))',review)
        self.assertLess(review.index('"PENCIL_REVIEW"'),review.index('"PENCIL_CLICK"'))
        self.assertLess(review.index('"PENCIL_CLICK"'),review.index('"pencil-review.receipt"'))
        self.assertIn("dataset.digits==='8264'",review)
        self.assertIn(b'e.isTrusted&&e.button===0&&e.detail>=1',driver.HTML)
        self.assertIn(b"?'yes':'multiple'",driver.HTML)

    def test_capture_scope_categories_do_not_include_window_ids(self):
        d=object.__new__(driver.BrowserDesktop)
        d.parent,d.toolbar,d.focus=200,300,201
        d.u=Mock()
        d.u.IsChild.side_effect=lambda parent,hwnd:(parent,hwnd) in ((200,201),(200,202),(300,301))
        for hwnd,scope in ((201,'bound-focus'),(200,'page-parent'),(202,'page-descendant'),
                           (300,'toolbar-parent'),(301,'toolbar-descendant'),(4567,'outside-page-toolbar')):
            state=driver.base.Gui(focus=201,capture=hwnd)
            self.assertEqual(d.capture_scope(state),scope)

    def test_actual_title_contract_is_shared_with_native_begin(self):
        import re
        here=Path(__file__).resolve().parent
        actual=re.findall(rb'<title>([^<>]+)</title>',driver.HTML)
        self.assertEqual(actual,[b'Owned pencil test'])
        native=(here.parent/'src/navigation_workflow_test.rs').read_text(encoding='utf-8')
        if 'pencil_title::expected_title(&self.phase)' not in native:
            # Reproduce the old Check::Begin fall-through on exactly the
            # title served by the existing synthetic transport.
            old=re.search(r'let expected_title = match self.phase.as_str\(\) \{(.*?)\};',native,re.S)
            self.assertIsNotNone(old)
            branch=re.search(r'"pencil"\s*=>\s*"([^"]+)"',old.group(1))
            expected=(branch or re.search(r'_\s*=>\s*"([^"]+)"',old.group(1))).group(1).encode()
            self.assertEqual(expected,actual[0],'Native Check::Begin can never admit the served pencil title')
            self.fail('Title must come from the same fixed synthetic fixture')
        doc=(here/'pencil-browser-fixture.html').read_bytes()
        self.assertEqual(driver.HTML,doc)
        contract=(here.parent/'src/navigation_workflow_test/pencil_title.rs').read_text(encoding='utf-8')
        self.assertIn('tools/pencil-browser-fixture.html',contract)
    def test_exact_nonce_loopback_only(self):
        nonce='1234567890abcdef'*2
        server,thread,hits=driver.server_for(nonce)
        try:
            op=urllib.request.build_opener(urllib.request.ProxyHandler({}))
            base=f'http://127.0.0.1:{server.server_address[1]}'
            with op.open(base+'/'+nonce+'/pencil',timeout=2) as r:
                self.assertEqual(r.read(),driver.HTML)
                self.assertEqual(r.headers['Content-Type'],'text/html; charset=utf-8')
            with self.assertRaises(urllib.error.HTTPError) as error:op.open(base+'/not-owned',timeout=2)
            self.assertEqual(error.exception.code,404)
            self.assertEqual(hits,['pencil','unexpected'])
            self.assertIn(b'default-src',driver.HTML)
        finally:
            server.shutdown();server.server_close();thread.join(timeout=2)
    def test_complete_log_records_only(self):
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log';log.write_text('PENCIL_BASE')
            report=driver.Reports(root,Live())
            def finish():
                time.sleep(.09)
                with log.open('a') as f:f.write('LINE 1 2 3\n')
            t=threading.Thread(target=finish);t.start()
            try:self.assertEqual(report.step(r'PENCIL_BASELINE (\d+) (\d+) (\d+)',2),('1','2','3'))
            finally:t.join(timeout=2)
    def test_wrong_phase_and_fail_are_not_pass(self):
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log'
            for line in ('PENCIL_REVIEW\n','FAIL begin\n','PASS pencil\n'):
                log.write_text(line)
                with self.assertRaises(RuntimeError):driver.Reports(root,Live()).step(r'PENCIL_DRAW (\d+)',1)
    def test_categorical_readiness_redacts_raw_failure_and_timeout(self):
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log'
            log.write_text('pencil-wait: startup-exact-title\nFAIL raw https://private.invalid/?key=secret\n')
            with self.assertRaises(RuntimeError) as result:
                driver.Reports(root,Live()).step(r'PENCIL_BASELINE (\d+) (\d+) (\d+)',1)
            self.assertIn('startup-exact-title',str(result.exception))
            self.assertNotIn('private.invalid',str(result.exception))
            self.assertNotIn('secret',str(result.exception))
            log.write_text('pencil-wait: native-page-toolbar-focus\n')
            with self.assertRaises(RuntimeError) as result:
                driver.Reports(root,Live()).step(r'PENCIL_BASELINE (\d+) (\d+) (\d+)',.08)
            self.assertIn('native-page-toolbar-focus',str(result.exception))
            log.write_text('pencil-wait: malformed https://private.invalid/secret\n')
            with self.assertRaises(RuntimeError) as result:
                driver.Reports(root,Live()).step(r'PENCIL_BASELINE (\d+) (\d+) (\d+)',.08)
            self.assertNotIn('private.invalid',str(result.exception))
            log.write_text('pencil-wait: secret-key-123\n')
            with self.assertRaises(RuntimeError) as result:
                driver.Reports(root,Live()).step(r'PENCIL_BASELINE (\d+) (\d+) (\d+)',.08)
            self.assertNotIn('secret-key-123',str(result.exception))
    def test_review_and_finished_waits_report_only_closed_categories(self):
        categories=('review-driver-receipt-pending','review-page-witness-pending',
                    'review-page-witness-not-ready','finished-command-pending',
                    'finished-acks-pending','finished-model-retiring')
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log'
            for label in categories:
                with self.subTest(label=label):
                    log.write_text('pencil-draw-wait: draw-cdp-verify draw-awaiting\n'
                                   'pencil-wait: '+label+'\n')
                    with self.assertRaisesRegex(RuntimeError,'deadline') as err:
                        driver.Reports(root,Live()).step(r'PASS pencil',.06)
                    self.assertIn('readiness='+label,str(err.exception))
                    log.write_text('pencil-wait: '+label+'\nPASS pencil\n')
                    self.assertEqual(driver.Reports(root,Live()).step(r'PASS pencil',.1),())
                log.write_text('pencil-wait: '+label+'-unknown\nPASS pencil\n')
                with self.assertRaisesRegex(RuntimeError,'Invalid readiness category') as err:
                    driver.Reports(root,Live()).step(r'PASS pencil',.1)
                self.assertNotIn(label,str(err.exception))
    def test_draw_stage_and_fault_are_independent_closed_categories_not_a_child(self):
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log'
            for stage,cause in (('draw-cdp-sample','draw-host-invalid'),
                                ('draw-create-child','draw-native-failed'),
                                ('draw-begin-not-observed','draw-awaiting')):
                log.write_text('pencil-draw-wait: '+stage+' '+cause+'\n')
                report=driver.Reports(root,Live())
                with self.assertRaisesRegex(RuntimeError,'deadline') as err:
                    report.step(r'PENCIL_DRAW (\d+)',.06)
                self.assertIn(stage+'/'+cause,str(err.exception))
            for line in ('draw-cdp-sample http://private.invalid',
                         'draw-awaiting draw-cdp-sample','draw-cdp-sample draw-sneaky-secret',
                         'draw-cdp-sample draw-host-invalid extra'):
                log.write_text('pencil-draw-wait: '+line+'\nPENCIL_DRAW 22\n')
                with self.assertRaisesRegex(RuntimeError,'Invalid') as err:
                    driver.Reports(root,Live()).step(r'PENCIL_DRAW (\d+)',.1)
                self.assertNotIn('secret',str(err.exception))
                self.assertNotIn('private.invalid',str(err.exception))
    def test_save_storage_and_probe_trace_only_refines_a_failed_owned_fixture(self):
        labels=('save-slot-missing','save-draft-missing','save-indeterminate',
                'save-probe-revoked','save-probe-owner-changed','save-probe-clock-regressed',
                'save-probe-expired','save-slot-unavailable','save-slot-changed',
                'save-model-unavailable','save-model-changed','save-model-invalid',
                'save-model-limit','save-model-not-found')
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log'
            for label in labels:
                with self.subTest(label=label):
                    log.write_text('pencil-draw-wait: draw-child-ready draw-'+label+'\n'
                                   'pencil-fail: finished final-ack-count-three\n')
                    with self.assertRaisesRegex(RuntimeError,'cause=final-ack-count-three') as err:
                        driver.Reports(root,Live()).step(r'PASS pencil',1)
                    self.assertIn('readiness=draw-child-ready/draw-'+label,str(err.exception))

    def test_save_expiry_probe_ordinal_and_limiting_cap_are_closed_failure_categories(self):
        stages=('save-probe-one','save-probe-two','save-probe-three','save-probe-four',
                'save-probe-five','save-probe-other')
        causes=tuple(prefix+cap for prefix in ('save-probe-expired-','save-indeterminate-expired-')
                     for cap in ('sample','verify','accepted','tie'))
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log'
            for stage in stages:
                for cause in causes:
                    log.write_text('pencil-draw-wait: draw-'+stage+' draw-'+cause+'\n'
                                   'pencil-fail: finished final-ack-count-three\n')
                    with self.assertRaisesRegex(RuntimeError,'cause=final-ack-count-three') as err:
                        driver.Reports(root,Live()).step(r'PASS pencil',.1)
                    self.assertIn('readiness=draw-'+stage+'/draw-'+cause,str(err.exception))
            for stage,cause in (('save-probe-six','save-probe-expired-sample'),
                                ('save-probe-one','save-probe-expired-private-key'),
                                ('save-probe-one','save-indeterminate-expired-http://private.invalid')):
                log.write_text('pencil-draw-wait: draw-'+stage+' draw-'+cause+'\n')
                with self.assertRaisesRegex(RuntimeError,'Invalid') as err:
                    driver.Reports(root,Live()).step(r'PASS pencil',.1)
                self.assertNotIn('private',str(err.exception))

    def test_draw_trace_covers_native_stages_and_cannot_authorize_input(self):
        base=Path(__file__).resolve().parents[1]
        sources=['src/navigation_workflow_test/pencil.rs','src/pencil_adapter.rs','src/pencil_host.rs','src/pencil_surface.rs']
        import re
        all_native=set(re.findall(r'"draw-([a-z][a-z-]+)"',''.join((base/f).read_text(encoding='utf-8') for f in sources)))
        # draw-model-pending uses the original single-category wait channel.
        self.assertFalse(driver.DRAW_STAGES & driver.DRAW_CAUSES)
        self.assertEqual(all_native-{'model-pending'},driver.DRAW_STAGES | driver.DRAW_CAUSES)
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log'
            log.write_text('pencil-draw-wait: draw-cdp-root draw-awaiting\n'
                           'pencil-draw-wait: draw-cdp-observer draw-host-invalid\n'
                           'FAIL protected private detail\n')
            with self.assertRaisesRegex(RuntimeError,'draw-cdp-observer/draw-host-invalid') as err:
                driver.Reports(root,Live()).step(r'PENCIL_DRAW (\d+)',1)
            self.assertNotIn('private detail',str(err.exception))
    def test_browser_gate_declares_same_layered_child_compatibility_as_packaging(self):
        # Windows 8+ compatibility is required by WS_EX_LAYERED with WS_CHILD.
        # Check the common input, regular binary link hook, and actual manifest
        # verification before test input or packaging. No special browser EXE.
        import xml.etree.ElementTree as X
        base=Path(__file__).resolve().parents[1]
        rel='packaging/windows-compatibility.manifest'
        self.assertTrue((base/rel).is_file(),'Missing shared manifest input')
        assembly=X.parse(base/rel).getroot()
        ns='urn:schemas-microsoft-com:compatibility.v1'
        self.assertEqual([child.tag for child in assembly],['{'+ns+'}compatibility'])
        ids={e.attrib['Id'].lower() for e in assembly.iter('{'+ns+'}supportedOS')}
        self.assertEqual(ids,{'{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}','{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}'})
        build=(base/'build.rs').read_text(encoding='utf-8')
        self.assertIn(rel,build)
        self.assertIn('rustc-link-arg-bin=literust-browser=/MANIFEST:EMBED',build)
        self.assertIn('rustc-link-arg-bin=literust-browser=/MANIFESTINPUT:',build)
        self.assertNotIn('/MANIFESTUAC',build)
        for name in ('pencil-draw-gate','annotation-layer-gate'):
            standalone=(base/f'.github/workflows/{name}.yml').read_text(encoding='utf-8')
            self.assertIn('Resolve-Path '+rel,standalone)
            self.assertIn('check-windows-manifest.py',standalone)
        for name in ('pencil-browser-gate','windows-build','office-candidate-installer','literust-release'):
            workflow=(base/f'.github/workflows/{name}.yml').read_text(encoding='utf-8')
            self.assertNotIn('/MANIFESTINPUT:',workflow)
            self.assertLess(workflow.index('cargo build --locked --release'),workflow.index('check-windows-manifest.py target/release/literust-browser.exe'))
            self.assertIn('check-windows-manifest.py target/release/literust-browser.exe',workflow)
        browser=(base/'.github/workflows/pencil-browser-gate.yml').read_text(encoding='utf-8')
        self.assertLess(browser.index('check-windows-manifest.py target/release/literust-browser.exe'),browser.index('python -B tools/pencil-browser-driver.py (Resolve-Path'))

    def test_manifest_verifier_requires_merged_guid_and_ordinary_uac(self):
        import xml.etree.ElementTree as X
        base=Path(__file__).resolve().parents[1]
        spec=importlib.util.spec_from_file_location('check_compat',base/'tools/check-windows-manifest.py')
        verifier=importlib.util.module_from_spec(spec);spec.loader.exec_module(verifier)
        xml=(base/'packaging/windows-compatibility.manifest').read_bytes()
        root=X.fromstring(xml)
        ns='urn:schemas-microsoft-com:asm.v3'
        trust=X.SubElement(root,'{'+ns+'}trustInfo')
        privileges=X.SubElement(X.SubElement(trust,'{'+ns+'}security'),'{'+ns+'}requestedPrivileges')
        uac=X.SubElement(privileges,'{'+ns+'}requestedExecutionLevel',level='asInvoker',uiAccess='false')
        verifier.verify_manifest(X.tostring(root))
        for level,ui in [('requireAdministrator','false'),('asInvoker','true'),('highestAvailable','false'),('asInvoker','')]:
            uac.set('level',level);uac.set('uiAccess',ui)
            with self.assertRaises(ValueError):verifier.verify_manifest(X.tostring(root))
        uac.set('level','asInvoker');uac.set('uiAccess','false')
        compat=next(iter(root))
        app=next(iter(compat))
        app.remove(next(iter(app)))
        with self.assertRaises(ValueError):verifier.verify_manifest(X.tostring(root))
        with self.assertRaises(ValueError):verifier.verify_manifest(xml) # compatibility-only input is not a merged EXE

    def test_child_native_failures_are_exact_fixed_causes(self):
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log'
            for cause in ('surface-create','surface-layered-attributes','surface-owner-recheck','surface-focus'):
                log.write_text('pencil-draw-wait: draw-create-child draw-'+cause+'\n')
                with self.assertRaisesRegex(RuntimeError,'deadline.*draw-create-child/draw-'+cause):
                    driver.Reports(root,Live()).step(r'PENCIL_DRAW (\d+)',.06)
            for cause in ('surface-http-private-invalid','surface-0x00000057'):
                log.write_text('pencil-draw-wait: draw-create-child draw-'+cause+'\nPENCIL_DRAW 33\n')
                with self.assertRaisesRegex(RuntimeError,'Invalid'):
                    driver.Reports(root,Live()).step(r'PENCIL_DRAW (\d+)',.06)
    def test_receipt_final_name_is_invisible_during_open_and_complete_at_commit(self):
        # Reproduce the Rust poller running just after the writer opens a new
        # file, before Python's buffered bytes reach it. The final receipt must
        # be absent all the way to atomic publish, never present with len==0.
        with tempfile.TemporaryDirectory() as root:
            final=Path(root)/'pencil-draw.receipt'
            observed=[];real_open=Path.open
            def opening(path,*args,**kwargs):
                f=real_open(path,*args,**kwargs)
                if args and args[0]=='xb':
                    observed.append(final.read_bytes() if final.exists() else None)
                return f
            real_link=driver.os.link
            def linking(src,dst):
                self.assertEqual(Path(dst),final)
                self.assertFalse(final.exists())
                self.assertEqual(Path(src).read_bytes(),b'ok\n')
                real_link(src,dst)
                self.assertEqual(final.read_bytes(),b'ok\n')
            with patch.object(Path,'open',opening), patch.object(driver.os,'link',linking):
                driver.receipt(root,'draw')
            self.assertEqual(observed,[None],'Reader must never observe a partial final receipt')
            self.assertEqual(final.read_bytes(),b'ok\n')
            self.assertEqual(list(Path(root).iterdir()),[final])
    def test_receipt_commit_exclusive_and_failed_staging_owned_only(self):
        with tempfile.TemporaryDirectory() as root:
            final=Path(root)/'pencil-draw.receipt';stage=Path(root)/'pencil-draw.receipt.pending'
            final.write_bytes(b'observed-invalid')
            with self.assertRaises(FileExistsError):driver.receipt(root,'draw')
            self.assertEqual(final.read_bytes(),b'observed-invalid')
            self.assertFalse(stage.exists())
            final.unlink();stage.write_bytes(b'prior-owner')
            with self.assertRaises(FileExistsError):driver.receipt(root,'draw')
            self.assertEqual(stage.read_bytes(),b'prior-owner')
            self.assertFalse(final.exists())
            stage.unlink()
            with patch.object(driver.os,'link',side_effect=OSError('synthetic commitment failure')) as commit:
                with self.assertRaises(OSError):driver.receipt(root,'draw')
            commit.assert_called_once()
            self.assertFalse(stage.exists());self.assertFalse(final.exists())
    def test_receipt_cleanup_never_unlinks_a_replaced_stage(self):
        with tempfile.TemporaryDirectory() as root:
            stage=Path(root)/'pencil-draw.receipt.pending'
            old=Path(root)/'displaced-owned-file'
            final=Path(root)/'pencil-draw.receipt'
            def replaced(src,dst):
                self.assertEqual(Path(src),stage)
                stage.rename(old)
                stage.write_bytes(b'not-owned')
                raise OSError('synthetic replacement')
            with patch.object(driver.os,'link',replaced):
                with self.assertRaises((OSError,RuntimeError)):driver.receipt(root,'draw')
            self.assertEqual(stage.read_bytes(),b'not-owned')
            self.assertEqual(old.read_bytes(),b'ok\n')
            self.assertFalse(final.exists())
    def test_fatal_fixture_category_never_acts_as_received_phase(self):
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log'
            for phase,cause in (('draw','receipt-invalid'),
                                ('undo-toolbar','hit-origin-occluded'),
                                ('undo','child-replaced')):
                log.write_text('pencil-fail: '+phase+' '+cause+'\nPENCIL_UNDO\n')
                with self.assertRaisesRegex(RuntimeError,'phase='+phase+'; cause='+cause):
                    driver.Reports(root,Live()).step(r'PENCIL_UNDO',.08)
            for phase,cause in (('draw','private.invalid/secret'),('secret-phase','receipt-invalid'),
                                ('receipt-invalid','draw'),('undo','receipt-invalid extra')):
                log.write_text('pencil-fail: '+phase+' '+cause+'\nPENCIL_UNDO\n')
                with self.assertRaisesRegex(RuntimeError,'Invalid') as err:
                    driver.Reports(root,Live()).step(r'PENCIL_UNDO',.08)
                self.assertNotIn('secret',str(err.exception))
                self.assertNotIn('private.invalid',str(err.exception))
    def test_finished_ack_failure_reports_exact_bounded_category_and_existing_trace(self):
        labels=('final-ack-witness-missing','final-ack-count-zero','final-ack-count-one',
                'final-ack-count-two','final-ack-count-three','final-ack-count-surplus',
                'final-ack-begin-refused','final-ack-undo-refused','final-ack-done-refused',
                'final-ack-action-refused','final-ack-action-command-refused',
                'final-ack-action-save-host-busy','final-ack-action-save-storage-refused',
                'final-ack-begin-mode','final-ack-undo-mode',
                'final-ack-done-mode','final-ack-action-mode','final-ack-order')
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log'
            for label in labels:
                with self.subTest(label=label):
                    log.write_text('pencil-draw-wait: draw-child-ready draw-retired\n'
                                   'pencil-fail: finished '+label+'\n')
                    with self.assertRaisesRegex(RuntimeError,'phase=finished; cause='+label+'; readiness=draw-child-ready/draw-retired'):
                        driver.Reports(root,Live()).step(r'PASS pencil',.05)
            log.write_text('pencil-fail: finished final-ack-private-key\n')
            with self.assertRaisesRegex(RuntimeError,'Invalid') as caught:
                driver.Reports(root,Live()).step(r'PASS pencil',.05)
            self.assertNotIn('private-key',str(caught.exception))
            log.write_text('pencil-fail: finished final-ack-action-save-storage-unchanged\n')
            with self.assertRaisesRegex(RuntimeError,'Invalid'):
                driver.Reports(root,Live()).step(r'PASS pencil',.05)

    def test_fatal_vocabulary_matches_rust_and_stage_is_not_raw(self):
        import re
        root=Path(__file__).resolve().parents[1]
        stage=(root/'src/navigation_workflow_test/pencil.rs').read_text(encoding='utf-8').split('fn failure_phase',1)[1].split('#[derive(Default)]',1)[0]
        causes=(root/'src/navigation_workflow_test/pencil_failure.rs').read_text(encoding='utf-8')
        self.assertEqual(set(re.findall(r'=> "([a-z-]+)"',stage)),driver.FAILURE_PHASES)
        self.assertEqual(set(re.findall(r'=>\s*(?:\{\s*)?"([a-z-]+)"',causes))|{'filesystem','json','native-call','unclassified'},driver.FAILURE_CAUSES)
        # Reject a partial diagnostic record just as existing phase records.
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log';log.write_text('pencil-fail: undo')
            report=driver.Reports(root,Live())
            with self.assertRaisesRegex(RuntimeError,'deadline'):report.step(r'PENCIL_UNDO',.03)
            with log.open('a') as f:f.write(' child-replaced\n')
            with self.assertRaisesRegex(RuntimeError,'phase=undo; cause=child-replaced'):report.step(r'PENCIL_UNDO',.05)
    def test_msvc_release_gate_does_not_guess_cargo_integration_test_directory(self):
        # webview2-com-sys 0.39.1 links WebView2LoaderStatic on MSVC. Keep
        # exactly the already required browser-adjacent pinned DLL; the
        # integration-test executable directory is managed by Cargo and is
        # not guaranteed to be target/release/deps.
        root=Path(__file__).resolve().parents[1]
        workflow=(root/'.github/workflows/pencil-browser-gate.yml').read_text(encoding='utf-8')
        copies=[line.strip() for line in workflow.splitlines()
                if line.strip().startswith('Copy-Item $loader[0].FullName ')]
        self.assertEqual(copies,['Copy-Item $loader[0].FullName target/release/WebView2Loader.dll'])
        self.assertIn("if ($loader.Count -ne 1) { throw 'Expected one pinned x64 WebView2Loader' }",workflow)
        self.assertIn('cargo test --locked --release --test pencil_adapter_state --test pencil_merged_regression',workflow)
        self.assertIn("if ($LASTEXITCODE -ne 0) { throw 'Release-mode pencil authority or cleanup gate failed' }",workflow)
        self.assertIn('python -B tools/pencil-browser-driver.py (Resolve-Path target/release/literust-browser.exe)',workflow)
        self.assertLess(workflow.index('check-windows-manifest.py target/release/literust-browser.exe'),
                        workflow.index(copies[0]))
    def test_receipts_exclusive_and_fixed_names(self):
        with tempfile.TemporaryDirectory() as root:
            driver.receipt(root,'baseline')
            self.assertEqual((Path(root)/'pencil-baseline.receipt').read_bytes(),b'ok\n')
            with self.assertRaises(FileExistsError):driver.receipt(root,'baseline')
            with self.assertRaises(RuntimeError):driver.receipt(root,'../bad')

if __name__=='__main__':unittest.main()
