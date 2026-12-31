package com.literust.browser

import android.system.Os
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.UUID

@RunWith(AndroidJUnit4::class)
class BrowserStoreTest {
    private lateinit var directory: File
    private val primary get() = File(directory, "browser-state-v1.json")
    private val recovery get() = File(directory, "browser-state-recovery-v1.json")

    @Before fun setUp() {
        val cache = InstrumentationRegistry.getInstrumentation().targetContext.cacheDir
        directory = File(cache, "literust-store-test-" + UUID.randomUUID())
        assertTrue(directory.mkdir())
    }

    @After fun cleanFixture() {
        val cache = InstrumentationRegistry.getInstrumentation().targetContext.cacheDir.canonicalFile
        // Only the unique disposable directory this test created, never the user's real store.
        if (::directory.isInitialized && directory.canonicalFile.parentFile == cache &&
            directory.name.startsWith("literust-store-test-")) directory.deleteRecursively()
    }

    @Test fun tabsVisitsAndBookmarksSurviveRecreationAndClosedIdsAreNotReused() {
        val store = BrowserStore(directory)
        val first = store.activeTab.id
        val a = "https://example.test/a"
        val b = "https://example.test/b"
        assertEquals(BrowserStore.BLANK, store.activeTab.url)
        assertTrue(store.updateTab(first, a, "A", true))
        assertTrue(store.toggleBookmark(a, "A"))
        val second = store.newTab()!!
        assertEquals(second.id, store.activeTab.id)
        assertTrue(store.updateTab(second.id, b, "B", true))
        assertTrue(store.selectTab(first))
        assertTrue(store.updateTab(first, a, "A updated"))
        assertEquals(listOf(BrowserPage(b,"B"),BrowserPage(a,"A updated")), store.history)
        val restored = BrowserStore(directory)
        assertEquals(store.tabs, restored.tabs)
        assertEquals(store.activeTab, restored.activeTab)
        assertEquals(store.history, restored.history)
        assertEquals(store.bookmarks, restored.bookmarks)
        assertTrue(restored.updateTab(first, a, "A revisited", true))
        assertEquals(listOf(a, b), restored.history.map { it.url })
        assertTrue(restored.closeTab(first))
        assertEquals(second.id,restored.activeTab.id)
        assertFalse(restored.updateTab(first, a, "Late callback",true))
        assertTrue(restored.closeTab(second.id))
        assertEquals(1, restored.tabs.size)
        assertEquals(BrowserStore.BLANK,restored.activeTab.url)
        assertTrue(restored.activeTab.id > second.id)
        assertEquals(2, restored.history.size)
        assertTrue(restored.isBookmarked(a))
        assertFalse(restored.toggleBookmark(a,"A"))
        assertFalse(BrowserStore(directory).isBookmarked(a))
    }

    @Test fun invalidUrlsCannotChangeAnExistingSnapshotOrBecomeBookmarks() {
        val store = BrowserStore(directory)
        val id = store.activeTab.id
        assertTrue(store.updateTab(id, "https://example.test/", "Synthetic", true))
        val original = primary.readBytes()
        for (url in listOf("file:///fixture", "content://example/fixture", "javascript:void(0)",
            "https://user:synthetic@example.test/", "vless://synthetic", "https://example.test/" + "x".repeat(8192))) {
            assertFalse(store.updateTab(id, url, "Unexpected", true))
            assertFalse(store.toggleBookmark(url, "Unexpected"))
        }
        assertFalse(store.toggleBookmark(BrowserStore.BLANK, "Blank"))
        assertArrayEquals(original, primary.readBytes())
        val title = " a\u0000b\u202ec" + "🌱".repeat(400)
        assertTrue(store.updateTab(id, "https://example.test/", title, true))
        assertTrue(store.activeTab.title.startsWith("abc"))
        assertTrue(store.activeTab.title.codePointCount(0, store.activeTab.title.length) <= 160)
        assertEquals(store.activeTab.title, BrowserStore(directory).activeTab.title)
    }

    @Test fun malformedOrNewerDataIsPreservedAndASeparateRecoveryCanBeReopened() {
        val originals = listOf("truncated".toByteArray(), "[2,2,1,[],[],[]]".toByteArray(),
            byteArrayOf(0xc3.toByte(), 0x28), "[1,3,1,[[1,\"about:blank\",\"\"],[1,\"about:blank\",\"\"]],[],[]]".toByteArray())
        for ((i, bytes) in originals.withIndex()) {
            val isolated = File(directory, "case$i").apply { assertTrue(mkdir()) }
            val initial = File(isolated, primary.name)
            val alternate = File(isolated, recovery.name)
            initial.writeBytes(bytes)
            val store = BrowserStore(isolated)
            assertTrue(store.recoveryMode)
            assertTrue(store.canPersist)
            val tab = store.newTab()!!
            assertTrue(store.updateTab(tab.id, "https://example.test/recovery", "Recovered", true))
            assertArrayEquals(bytes, initial.readBytes())
            assertTrue(alternate.isFile)
            val reopened = BrowserStore(isolated)
            assertTrue(reopened.recoveryMode)
            assertEquals(store.activeTab,reopened.activeTab)
            // Two invalid files must not be replaced by an empty default on the next launch.
            alternate.writeText("[")
            val blocked = BrowserStore(isolated)
            assertFalse(blocked.canPersist)
            assertNull(blocked.newTab())
            assertArrayEquals(bytes, initial.readBytes())
            assertEquals("[", alternate.readText())
        }
    }

    @Test fun olderInstanceRefusesItsStaleWriteAndAdoptsThePeerSnapshot() {
        val first = BrowserStore(directory)
        val old = BrowserStore(directory)
        val id = first.newTab()!!.id
        val bytes = primary.readBytes()
        assertFalse(old.updateTab(1, "https://example.test/stale", "Stale", true))
        assertArrayEquals(bytes,primary.readBytes())
        assertEquals(id,old.activeTab.id)
        val next = old.newTab()!!
        assertTrue(next.id > id)
        assertFalse(first.selectTab(1))
        assertEquals(next, first.activeTab)
    }

    @Test fun deniedFirstCommitDoesNotPublishAnEditOrConsumeAnId() {
        val store = BrowserStore(directory)
        val before = store.tabs
        Os.chmod(directory.path, 0x140) // 0500: app may read/traverse, but not create files.
        try {
            assertNull(store.newTab())
            assertEquals(before, store.tabs)
            assertFalse(primary.exists())
        } finally {
            Os.chmod(directory.path, 0x1c0) // 0700: restore this disposable directory.
        }
        assertEquals(2L, store.newTab()!!.id)
        assertEquals(store.tabs, BrowserStore(directory).tabs)
    }

    @Test fun limitsDoNotEvictBookmarksOrOpenTabs() {
        fun row(i: Int) = "[\"https://example.test/p$i\",\"page $i\"]"
        val pages = (0 until BrowserStore.MAX_BOOKMARKS).joinToString(",") { row(it) }
        val visits = (0 until BrowserStore.MAX_HISTORY).joinToString(",") { row(it) }
        val tabs = (1..BrowserStore.MAX_TABS).joinToString(",") { "[$it,\"about:blank\",\"\"]" }
        primary.writeText("[1,${BrowserStore.MAX_TABS + 1},1,[$tabs],[$visits],[$pages]]")
        val store = BrowserStore(directory)
        assertFalse(store.recoveryMode)
        val before = primary.readBytes()
        val url = "https://example.test/new"
        assertNull(store.newTab())
        assertFalse(store.toggleBookmark(url, "No capacity"))
        assertArrayEquals(before,primary.readBytes())
        assertTrue(store.updateTab(1, url, "Visited", true))
        assertEquals(BrowserStore.MAX_HISTORY,store.history.size)
        assertEquals(url, store.history.first().url)
        assertTrue(store.bookmarks.any { it.url.endsWith("/p${BrowserStore.MAX_BOOKMARKS - 1}") })
        assertEquals(BrowserStore.MAX_TABS, store.tabs.size)
    }
}
