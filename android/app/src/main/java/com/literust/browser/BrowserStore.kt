package com.literust.browser

import android.content.Context
import android.util.AtomicFile
import android.util.JsonReader
import android.util.JsonToken
import android.util.JsonWriter
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.io.StringReader
import java.io.StringWriter
import java.nio.ByteBuffer

data class BrowserTab(val id: Long, val url: String, val title: String)
data class BrowserPage(val url: String, val title: String)

/**
 * App-private normal-browsing state. Only tabs, visits and saved page URLs/titles are stored;
 * URLs can contain private query strings. No cookies, HTTP auth fields, WebView objects or
 * arbitrary Bundles are serialized. The JSON format is a fixed, versioned tuple:
 * [version, nextId, activeId, [[id,url,title], ...], [[historyUrl,title], ...],
 * [[bookmarkUrl,title], ...]]. Unknown/truncated/over-budget documents are never overwritten.
 *
 * A corrupt primary is left in place. New browsing uses a separate recovery file, including on
 * subsequent launches. If both are corrupt or unreadable, no writes are attempted. Store
 * operations are synchronous; an edit is published only after its exact bytes can be read back.
 */
class BrowserStore internal constructor(private val directory: File) {
    constructor(context: Context) : this(context.noBackupFilesDir)

    private data class State(
        val nextId: Long = 2,
        val active: Long = 1,
        val tabs: List<BrowserTab> = listOf(BrowserTab(1, BLANK, "")),
        val history: List<BrowserPage> = emptyList(),
        val bookmarks: List<BrowserPage> = emptyList()
    )

    private sealed class Read {
        data class Bytes(val value: ByteArray) : Read()
        object Missing : Read()
        object Oversize : Read()
        object Unavailable : Read()
    }

    private var snapshot = State()
    private var file = File(directory, PRIMARY)
    private var expected: ByteArray? = null
    var recoveryMode: Boolean = false
        private set
    var canPersist: Boolean = false
        private set

    // No mutable collection escapes, including to a caller that casts a returned List.
    val tabs: List<BrowserTab> get() = snapshot.tabs.toList()
    val activeTab: BrowserTab get() = snapshot.tabs.first { it.id == snapshot.active }
    val history: List<BrowserPage> get() = snapshot.history.toList()
    val bookmarks: List<BrowserPage> get() = snapshot.bookmarks.toList()

    init {
        synchronized(processLock) {
            val primary = read(file)
            val alternate = File(directory, RECOVERY)
            if (primary === Read.Missing) {
                // If the original disappeared after recovery began, do not ignore surviving data.
                val recovery = read(alternate)
                if (recovery === Read.Missing) load(primary) else {
                    recoveryMode = true
                    file = alternate
                    load(recovery)
                }
            } else if (!load(primary) && primary !== Read.Unavailable) {
                // This handles a syntactically corrupt state or a newer unsupported version.
                recoveryMode = true
                file = alternate
                load(read(file))
            }
        }
    }

    /** Missing is a genuine first run; never use it as a substitute for a read/parse error. */
    private fun load(read: Read): Boolean {
        when (read) {
            Read.Missing -> {
                snapshot = State()
                expected = null
            }
            is Read.Bytes -> {
                snapshot = decode(read.value) ?: return false
                expected = read.value
            }
            else -> return false
        }
        canPersist = true
        return true
    }

    fun newTab(): BrowserTab? {
        var made: BrowserTab? = null
        val accepted = edit { s ->
            if (s.tabs.size >= MAX_TABS || s.nextId == Long.MAX_VALUE) return@edit null
            val tab = BrowserTab(s.nextId, BLANK, "")
            made = tab
            s.copy(nextId = s.nextId + 1, active = tab.id, tabs = s.tabs + tab)
        }
        return if (accepted) made else null
    }

    fun selectTab(id: Long): Boolean = edit { s ->
        if (s.tabs.none { it.id == id }) null else s.copy(active = id)
    }

    fun closeTab(id: Long): Boolean = edit { s ->
        val index = s.tabs.indexOfFirst { it.id == id }
        if (index < 0) return@edit null
        if (s.tabs.size == 1) {
            if (s.nextId == Long.MAX_VALUE) return@edit null
            val blank = BrowserTab(s.nextId, BLANK, "")
            s.copy(nextId = s.nextId + 1, active = blank.id, tabs = listOf(blank))
        } else {
            val rest = s.tabs.filterNot { it.id == id }
            val next = if (s.active == id) rest[index.coerceAtMost(rest.lastIndex)].id else s.active
            s.copy(active = next, tabs = rest)
        }
    }

    fun updateTab(id: Long, url: String, title: String, recordHistory: Boolean = false): Boolean {
        if (url != BLANK && !safeWeb(url)) return false
        val label = if (url == BLANK) "" else cleanTitle(title)
        return edit { s ->
            val previous = s.tabs.find { it.id == id } ?: return@edit null
            val updated = BrowserTab(id, url, label)
            val page = BrowserPage(url, label)
            // A late title for the current document may enrich an existing record, not insert a
            // visit, move it to the top, or rename an unrelated URL.
            val visits = when {
                url == BLANK -> s.history
                recordHistory -> (listOf(page) + s.history.filterNot { it.url == url }).take(MAX_HISTORY)
                previous.url == url && label.isNotEmpty() -> s.history.map { if (it.url == url) page else it }
                else -> s.history
            }
            s.copy(tabs = s.tabs.map { if (it.id == id) updated else it }, history = visits)
        }
    }

    fun isBookmarked(url: String): Boolean = snapshot.bookmarks.any { it.url == url }

    /** Returns resulting membership, not a success flag. Re-read it when presenting a result. */
    fun toggleBookmark(url: String, title: String): Boolean {
        if (!safeWeb(url)) return false
        edit { s ->
            if (s.bookmarks.any { it.url == url }) {
                s.copy(bookmarks = s.bookmarks.filterNot { it.url == url })
            } else {
                // Never evict an existing saved bookmark to make room.
                if (s.bookmarks.size >= MAX_BOOKMARKS) return@edit null
                s.copy(bookmarks = listOf(BrowserPage(url, cleanTitle(title))) + s.bookmarks)
            }
        }
        return isBookmarked(url)
    }

    private inline fun edit(transform: (State) -> State?): Boolean = synchronized(processLock) {
        if (!canPersist) return false
        // An older Activity/store must never clobber a newer snapshot. Adopt a valid peer write
        // and refuse this stale operation; a new explicit action can then apply to current state.
        when (val current = read(file)) {
            is Read.Bytes -> if (expected?.contentEquals(current.value) != true) {
                canPersist = false
                load(current)
                return false
            }
            Read.Missing -> if (expected != null) {
                canPersist = false
                return false
            }
            else -> return false
        }
        val next = transform(snapshot) ?: return false
        if (next == snapshot) return true
        val encoded = encode(next)
        if (encoded.size > MAX_BYTES) return false
        val atomic = AtomicFile(file)
        try {
            val stream = atomic.startWrite()
            try {
                stream.write(encoded)
                atomic.finishWrite(stream)
            } catch (ex: IOException) {
                atomic.failWrite(stream)
                return false
            }
        } catch (ex: IOException) {
            return false
        } catch (ex: SecurityException) {
            return false
        }
        val durable = read(file) as? Read.Bytes ?: return false
        if (!durable.value.contentEquals(encoded)) return false
        expected = encoded
        snapshot = next
        true
    }

    private fun read(base: File): Read {
        return try {
            if (!directory.isDirectory || !directory.canRead()) return Read.Unavailable
            AtomicFile(base).openRead().use { input ->
                val bytes = ByteArrayOutputStream()
                val chunk = ByteArray(8192)
                while (true) {
                    val count = input.read(chunk)
                    if (count < 0) break
                    if (count > MAX_BYTES - bytes.size()) return Read.Oversize
                    bytes.write(chunk, 0, count)
                }
                Read.Bytes(bytes.toByteArray())
            }
        } catch (ex: FileNotFoundException) {
            if (base.exists() || File(base.path + ".bak").exists()) Read.Unavailable else Read.Missing
        } catch (ex: IOException) {
            Read.Unavailable
        } catch (ex: SecurityException) {
            Read.Unavailable
        }
    }

    private fun encode(s: State): ByteArray {
        val text = StringWriter()
        JsonWriter(text).use { w ->
            w.beginArray().value(1L).value(s.nextId).value(s.active)
            w.beginArray()
            for (tab in s.tabs) w.beginArray().value(tab.id).value(tab.url).value(tab.title).endArray()
            w.endArray()
            for (list in listOf(s.history, s.bookmarks)) {
                w.beginArray()
                for (page in list) w.beginArray().value(page.url).value(page.title).endArray()
                w.endArray()
            }
            w.endArray()
        }
        return text.toString().toByteArray(Charsets.UTF_8)
    }

    private fun decode(bytes: ByteArray): State? {
        return try {
            // Strict UTF-8: don't silently turn an invalid byte sequence into replacement text.
            val input = Charsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes)).toString()
            JsonReader(StringReader(input)).use { r ->
                r.isLenient = false
                fun positive(): Long {
                    require(r.peek() == JsonToken.NUMBER)
                    val raw = r.nextString()
                    require(raw.length in 1..19 && raw.first() in '1'..'9' && raw.all { it in '0'..'9' })
                    return raw.toLong()
                }
                fun string(): String { require(r.peek() == JsonToken.STRING); return r.nextString() }
                fun page(blankAllowed: Boolean): BrowserPage {
                    val url = string()
                    val title = string()
                    require(if (url == BLANK) blankAllowed && title.isEmpty() else safeWeb(url))
                    require(title.length <= 2 * MAX_TITLE_POINTS && cleanTitle(title) == title)
                    return BrowserPage(url, title)
                }
                fun pages(max: Int): List<BrowserPage> {
                    val result = ArrayList<BrowserPage>()
                    val seen = HashSet<String>()
                    r.beginArray()
                    while (r.hasNext()) {
                        require(result.size < max)
                        r.beginArray()
                        val p = page(false)
                        require(seen.add(p.url))
                        r.endArray()
                        result += p
                    }
                    r.endArray()
                    return result
                }
                r.beginArray()
                require(positive() == 1L)
                val next = positive()
                val active = positive()
                val tabs = ArrayList<BrowserTab>()
                val ids = HashSet<Long>()
                r.beginArray()
                while (r.hasNext()) {
                    require(tabs.size < MAX_TABS)
                    r.beginArray()
                    val id = positive()
                    require(id < next && ids.add(id))
                    val p = page(true)
                    r.endArray()
                    tabs += BrowserTab(id, p.url, p.title)
                }
                r.endArray()
                require(active in ids)
                val s = State(next, active, tabs, pages(MAX_HISTORY), pages(MAX_BOOKMARKS))
                r.endArray()
                require(r.peek() == JsonToken.END_DOCUMENT)
                s
            }
        } catch (ex: IOException) {
            null
        } catch (ex: IllegalArgumentException) {
            null
        } catch (ex: IllegalStateException) {
            null
        }
    }

    private fun safeWeb(url: String): Boolean =
        url.isNotEmpty() && url.length <= MAX_URL_BYTES &&
            url.toByteArray(Charsets.UTF_8).size <= MAX_URL_BYTES && NativeNavigation.isSafeWebUrl(url)

    private fun cleanTitle(raw: String): String {
        val text = StringBuilder()
        var cursor = 0
        var points = 0
        // Web content controls the title. Bound work as well as persisted output.
        while (cursor < minOf(raw.length, MAX_TITLE_POINTS * 8) && points < MAX_TITLE_POINTS) {
            val cp = raw.codePointAt(cursor)
            cursor += Character.charCount(cp)
            if (Character.isISOControl(cp) || cp in 0xd800..0xdfff ||
                cp in 0x202a..0x202e || cp in 0x2066..0x2069) continue
            text.appendCodePoint(cp)
            points++
        }
        return text.toString().trim()
    }

    companion object {
        const val BLANK = "about:blank"
        const val MAX_TABS = 24
        const val MAX_HISTORY = 128
        const val MAX_BOOKMARKS = 128
        private const val MAX_BYTES = 4 * 1024 * 1024
        private const val MAX_TITLE_POINTS = 160
        private const val MAX_URL_BYTES = 8192
        private const val PRIMARY = "browser-state-v1.json"
        private const val RECOVERY = "browser-state-recovery-v1.json"
        private val processLock = Any()
    }
}
