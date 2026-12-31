package com.literust.browser;

import android.content.SharedPreferences;
import android.os.Process;
import androidx.test.core.app.ActivityScenario;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import org.junit.Test;
import org.junit.runner.RunWith;
import static com.literust.browser.BrowserUi.*;
import static org.junit.Assert.*;

/** Separate instrumentation invocation after adb force-stop; same APK and same app data. */
@RunWith(AndroidJUnit4.class)
public class BrowserColdStartTest {
    @Test public void restoresSavedPageInANewProcess() throws Exception {
        requireDisposable(); BrowserAcceptanceTest.enableViewIds();
        SharedPreferences handoff = receipt();
        String nonce = handoff.getString("warm", null);
        int port = handoff.getInt("port", -1), oldPid = handoff.getInt("pid", -1);
        assertNotNull("Warm UI journey must finish before the cold phase", nonce);
        assertTrue("Missing warm process evidence", oldPid > 0);
        assertNotEquals("Same-process Activity recreation is not a cold launch", oldPid, Process.myPid());
        long first = handoff.getLong("first", -1), second = handoff.getLong("second", -1);
        assertTrue(first > 0 && second > 0 && first != second);
        try (LocalPages pages = new LocalPages(nonce, port)) {
            BrowserStore stored = store();
            assertEquals(2, stored.getTabs().size()); assertEquals(first, stored.getActiveTab().getId());
            assertEquals(pages.url("b"), stored.getActiveTab().getUrl());
            assertTrue(stored.isBookmarked(pages.url("b")));
            assertTrue(stored.getHistory().stream().anyMatch(p -> p.getUrl().equals(pages.url("a"))));
            try (ActivityScenario<MainActivity> s = ActivityScenario.launch(MainActivity.class)) {
                // The old process and HTTP listener are gone. Only an actual GET
                // to this newly rebound, no-store origin can satisfy assertPage.
                assertPage(s, pages, "b");
                assertEquals("Inactive tab must not load in background", 0, pages.hits("c"));
                pickTab(s, pages.url("c")); assertPage(s, pages, "c");
                assertEquals(second, store().getActiveTab().getId());
                selectLibrary(s, "Закладки", pages.url("b")); assertPage(s, pages, "b");
                proof("new process: saved active page loaded from rebound loopback origin; inactive tab, bookmark and history retained");
            }
        }
    }
}
