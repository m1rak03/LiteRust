package com.literust.browser;

import android.app.Instrumentation;
import android.app.UiAutomation;
import android.content.Context;
import android.content.SharedPreferences;
import android.content.pm.ApplicationInfo;
import android.graphics.Rect;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.InputDevice;
import android.view.MotionEvent;
import android.view.View;
import android.view.accessibility.AccessibilityNodeInfo;
import android.webkit.WebView;
import android.widget.EditText;
import androidx.test.core.app.ActivityScenario;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONObject;
import org.json.JSONArray;
import java.util.ArrayDeque;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.BooleanSupplier;
import java.util.function.Function;
import static org.junit.Assert.*;

/** Only real app views, actual WebView callbacks/DOM, and system accessibility dialog rows. */
final class BrowserUi {
    static final Instrumentation inst = InstrumentationRegistry.getInstrumentation();
    static final Context ctx = inst.getTargetContext();
    private BrowserUi() {}

    static void requireDisposable() {
        assertEquals("Run only against a fresh disposable emulator", "1",
                InstrumentationRegistry.getArguments().getString("literustDisposable"));
        assertEquals("com.literust.browser", ctx.getPackageName());
        assertTrue("Run a debug APK on an emulator only", (ctx.getApplicationInfo().flags &
                ApplicationInfo.FLAG_DEBUGGABLE) != 0 && ("ranchu".equals(Build.HARDWARE) ||
                "goldfish".equals(Build.HARDWARE) || Build.MODEL.startsWith("sdk_gphone") ||
                Build.FINGERPRINT.startsWith("generic")));
    }

    static SharedPreferences receipt() {
        return ctx.getSharedPreferences("literust-instrumentation-cold-receipt", Context.MODE_PRIVATE);
    }
    static BrowserStore store() { return new BrowserStore(ctx); }

    static <T> T ui(ActivityScenario<MainActivity> s, Function<MainActivity,T> fn) {
        AtomicReference<T> result = new AtomicReference<>();
        s.onActivity(a -> result.set(fn.apply(a)));
        return result.get();
    }

    static void await(String reason, BooleanSupplier condition) {
        long deadline = SystemClock.uptimeMillis() + 18000;
        do {
            if (condition.getAsBoolean()) return;
            SystemClock.sleep(75);
        } while (SystemClock.uptimeMillis() < deadline);
        fail("Timed out: " + reason);
    }

    static void click(ActivityScenario<MainActivity> s, int id) {
        s.onActivity(a -> {
            View v = a.findViewById(id);
            assertNotNull("Required control missing: " + id, v);
            assertTrue("Required control not shown/enabled", v.isShown() && v.isEnabled());
            assertTrue("Control has no click handler", v.performClick());
        });
    }

    static void submit(ActivityScenario<MainActivity> s, String input) {
        s.onActivity(a -> ((EditText)a.findViewById(R.id.address)).setText(input));
        click(s, R.id.go);
    }

    // The test does not replace any WebViewClient or add a JavaScript interface.
    static String js(ActivityScenario<MainActivity> s, String script) {
        CountDownLatch done = new CountDownLatch(1);
        AtomicReference<String> out = new AtomicReference<>();
        s.onActivity(a -> {
            WebView w = a.findViewById(R.id.webview);
            assertNotNull("Active WebView missing", w);
            w.evaluateJavascript(script, value -> { out.set(value); done.countDown(); });
        });
        try { assertTrue("WebView callback timed out", done.await(5, TimeUnit.SECONDS)); }
        catch (InterruptedException e) { Thread.currentThread().interrupt(); throw new AssertionError(e); }
        return out.get();
    }

    static void assertPage(ActivityScenario<MainActivity> s, LocalPages pages, String page) {
        await("HTTP receipt and committed foreground WebView " + page, () -> pages.hits(page) > 0 &&
            ui(s, a -> {
                WebView w = a.findViewById(R.id.webview);
                return w != null && w.isShown() && pages.url(page).equals(w.getUrl()) &&
                        pages.title(page).equals(w.getTitle());
            }));
        assertEquals(JSONObject.quote(pages.marker(page)), js(s, "document.querySelector('#marker').textContent"));
        await("session committed " + page, () -> pages.url(page).equals(store().getActiveTab().getUrl()));
    }

    // Hit the real link in the WebView via a touchscreen event. Coordinates
    // come from this visible document, not emulator dimensions or a guessed grid.
    static void followFixtureLink(ActivityScenario<MainActivity> s) throws Exception {
        JSONArray point = new JSONArray(js(s, "(function(){var r=document.getElementById('next').getBoundingClientRect();return [(r.left+r.width/2)*devicePixelRatio,(r.top+r.height/2)*devicePixelRatio];})()"));
        final float dx = (float)point.getDouble(0), dy = (float)point.getDouble(1);
        int[] origin = ui(s, a -> {
            WebView view = a.findViewById(R.id.webview); int[] xy = new int[2];
            assertTrue("Link out of WebView bounds", dx >= 0 && dx < view.getWidth() && dy >= 0 && dy < view.getHeight());
            view.getLocationOnScreen(xy); return xy;
        });
        tap(inst.getUiAutomation(), origin[0]+dx, origin[1]+dy);
    }

    private static boolean listRow(AccessibilityNodeInfo node) {
        for (int i=0; i<16 && node!=null; i++,node=node.getParent()) {
            if (String.valueOf(node.getClassName()).endsWith("ListView") ||
                    "android:id/select_dialog_listview".equals(node.getViewIdResourceName())) return true;
        }
        return false;
    }

    // PopupMenu and AlertDialog are separate native windows. Tap the *observed*
    // node bounds, never guessed coordinates or a physical-screen global action.
    static void tapDialog(String text, boolean contains, String androidId) {
        UiAutomation auto = inst.getUiAutomation();
        AtomicReference<Rect> found = new AtomicReference<>();
        await("owned dialog row: " + (androidId != null ? androidId : text), () -> {
            AccessibilityNodeInfo root = auto.getRootInActiveWindow();
            if (root == null || !ctx.getPackageName().contentEquals(
                    root.getPackageName() == null ? "" : root.getPackageName())) return false;
            ArrayDeque<AccessibilityNodeInfo> q = new ArrayDeque<>();
            q.add(root);
            while (!q.isEmpty()) {
                AccessibilityNodeInfo node = q.remove();
                CharSequence cs = node.getText(); String label = cs == null ? "" : cs.toString();
                if (node.isVisibleToUser() && node.isEnabled() &&
                        (androidId != null ? androidId.equals(node.getViewIdResourceName()) :
                        (contains ? label.contains(text) && listRow(node) : label.equals(text)))) {
                    Rect r = new Rect(); node.getBoundsInScreen(r);
                    if (r.width() > 1 && r.height() > 1) { found.set(r); return true; }
                }
                for (int i=0; i<node.getChildCount(); i++) {
                    AccessibilityNodeInfo child = node.getChild(i); if (child != null) q.add(child);
                }
            }
            return false;
        });
        Rect r = found.get(); tap(auto, r.exactCenterX(), r.exactCenterY());
    }
    private static void tap(UiAutomation auto,float x,float y) {
        long now = SystemClock.uptimeMillis();
        for (int action : new int[]{MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP}) {
            MotionEvent event = MotionEvent.obtain(now, SystemClock.uptimeMillis(), action, x, y, 0);
            event.setSource(InputDevice.SOURCE_TOUCHSCREEN);
            try { assertTrue("Touch did not reach emulator", auto.injectInputEvent(event, true)); }
            finally { event.recycle(); }
        }
    }
    static void pickTab(ActivityScenario<MainActivity> s, String url) {
        click(s, R.id.tabs); tapDialog(url, true, null);
    }
    static void tabAction(ActivityScenario<MainActivity> s, String androidId) {
        click(s, R.id.tabs); tapDialog(null, false, androidId);
    }
    static void selectLibrary(ActivityScenario<MainActivity> s, String menuText, String url) {
        click(s, R.id.menu); tapDialog(menuText, false, null); tapDialog(url, true, null);
    }
    static void proof(String msg) {
        Bundle b = new Bundle(); b.putString("literustProof", "PASS: " + msg);
        inst.sendStatus(2,b);
    }
}
