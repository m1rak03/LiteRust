package com.literust.browser

/** Only the address bar may call resolve: page redirects never become search queries. */
object NativeNavigation {
    init { System.loadLibrary("literust_android_core") }

    @JvmStatic external fun resolve(input: String): String?
    @JvmStatic external fun isSafeWebUrl(url: String): Boolean
}
