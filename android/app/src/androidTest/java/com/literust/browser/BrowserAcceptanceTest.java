package com.literust.browser;

import android.accessibilityservice.AccessibilityServiceInfo;
import android.content.pm.ActivityInfo;
import android.content.res.Configuration;
import android.os.Process;
import android.webkit.WebSettings;
import android.widget.EditText;
import android.webkit.WebView;
import android.view.View;
import androidx.test.core.app.ActivityScenario;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import org.junit.Test;
import org.junit.runner.RunWith;
import static com.literust.browser.BrowserUi.*;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public class BrowserAcceptanceTest {
    @Test public void userJourneyOnRealWebView() throws Exception {
        requireDisposable();
        assertFalse("Stale acceptance marker: use a fresh emulator; do not replace data", receipt().contains("warm"));
        BrowserStore before = store();
        assertEquals(1, before.getTabs().size());
        assertEquals("about:blank", before.getActiveTab().getUrl());
        assertTrue("Refuse to modify pre-existing user data", before.getHistory().isEmpty() && before.getBookmarks().isEmpty());

        // Exercise the JNI library actually packaged for this emulator ABI.
        assertEquals("https://example.org/", NativeNavigation.resolve("example.org"));
        assertEquals("about:blank", NativeNavigation.resolve(""));
        for (String rejected : new String[]{"intent:#Intent;S.token=synthetic;end",
                "vless://synthetic@example.test:443", "content://fixture/private", "data:text/plain,fixture",
                "javascript:alert(0)", "https://sample:synthetic@example.test/",
                new String(new char[]{'\uD800'})}) {
            assertNull("Native resolver must not turn forbidden input into search", NativeNavigation.resolve(rejected));
            assertFalse(NativeNavigation.isSafeWebUrl(rejected));
        }
        enableViewIds();

        try (LocalPages pages = new LocalPages();
             ActivityScenario<MainActivity> s = ActivityScenario.launch(MainActivity.class)) {
            long first = store().getActiveTab().getId();
            assertEquals(pages.url("a"), NativeNavigation.resolve(pages.url("a").substring("http://".length())));
            submit(s, pages.url("a").substring("http://".length()));
            assertPage(s, pages, "a");
            s.onActivity(a -> {
                WebView w = a.findViewById(R.id.webview); WebSettings ws = w.getSettings();
                assertFalse(ws.getAllowFileAccess()); assertFalse(ws.getAllowContentAccess());
                assertEquals(WebSettings.MIXED_CONTENT_NEVER_ALLOW, ws.getMixedContentMode());
            });
            followFixtureLink(s);
            assertPage(s, pages, "b");
            click(s, R.id.back); assertPage(s, pages, "a");
            click(s, R.id.forward); assertPage(s, pages, "b");
            int visits = pages.hits("b");
            click(s, R.id.reload);
            await("reload reached local HTTP origin", () -> pages.hits("b") > visits);
            assertPage(s, pages, "b");

            // This is intentionally not a real VPN key. Verify that the app stays
            // on the same live document, not simply that the field text changed.
            submit(s, "vless://synthetic@example.test:443");
            inst.waitForIdleSync(); assertPage(s, pages, "b");
            assertEquals(pages.url("b"), ui(s, a -> ((EditText)a.findViewById(R.id.address)).getText().toString()));
            assertTrue(store().getHistory().stream().allMatch(p ->
                    p.getUrl().equals(pages.url("a")) || p.getUrl().equals(pages.url("b"))));
            click(s, R.id.bookmark); await("bookmark committed", () -> store().isBookmarked(pages.url("b")));

            tabAction(s, "android:id/button1");
            await("new blank tab", () -> store().getTabs().size() == 2 &&
                    store().getActiveTab().getUrl().equals("about:blank"));
            assertTrue(ui(s, a -> { View home = a.findViewById(R.id.home); return home != null && home.isShown(); }));
            long second = store().getActiveTab().getId(); assertNotEquals(first, second);
            submit(s, pages.url("c")); assertPage(s, pages, "c");
            pickTab(s, pages.url("b")); assertPage(s, pages, "b");
            assertEquals(first, store().getActiveTab().getId());
            pickTab(s, pages.url("c")); assertPage(s, pages, "c");
            selectLibrary(s, "История", pages.url("a")); assertPage(s, pages, "a");
            assertEquals(second, store().getActiveTab().getId());
            selectLibrary(s, "Закладки", pages.url("b")); assertPage(s, pages, "b");
            submit(s, pages.url("c")); assertPage(s, pages, "c");
            // Close only the fresh third test tab. The two real fixtures survive.
            tabAction(s, "android:id/button1"); await("temporary tab created", () -> store().getTabs().size() == 3);
            tabAction(s, "android:id/button2"); await("only temporary tab closed", () -> store().getTabs().size() == 2);
            pickTab(s, pages.url("b")); assertPage(s, pages, "b");
            assertEquals(first, store().getActiveTab().getId());

            int initial = ui(s, a -> a.getResources().getConfiguration().orientation);
            int rotated = initial == Configuration.ORIENTATION_LANDSCAPE ?
                    Configuration.ORIENTATION_PORTRAIT : Configuration.ORIENTATION_LANDSCAPE;
            int request = rotated == Configuration.ORIENTATION_LANDSCAPE ?
                    ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE : ActivityInfo.SCREEN_ORIENTATION_PORTRAIT;
            s.onActivity(a -> a.setRequestedOrientation(request));
            await("physical orientation change", () -> ui(s, a -> a.getResources().getConfiguration().orientation == rotated));
            assertPage(s, pages, "b");
            s.recreate();
            assertPage(s, pages, "b");
            BrowserStore end = store();
            assertEquals(2, end.getTabs().size());
            assertEquals(first, end.getActiveTab().getId());
            assertTrue(end.isBookmarked(pages.url("b")));
            assertTrue(end.getHistory().stream().anyMatch(p -> p.getUrl().equals(pages.url("c"))));
            assertTrue("Could not save test-only handoff", receipt().edit().putString("warm", pages.nonce)
                    .putInt("port", pages.port).putInt("pid", Process.myPid())
                    .putLong("first", first).putLong("second", second).commit());
            proof("real Rust JNI and local HTTP WebView; native controls, history, bookmarks, tabs, rotation and recreation");
        }
    }

    static void enableViewIds() {
        AccessibilityServiceInfo info = inst.getUiAutomation().getServiceInfo();
        info.flags |= AccessibilityServiceInfo.FLAG_REPORT_VIEW_IDS;
        inst.getUiAutomation().setServiceInfo(info);
    }
}
