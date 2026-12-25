package com.flowbase.mobile

import java.net.URI

private fun origin(url: String?, rootOnly: Boolean): String? {
    val uri = runCatching { URI(url ?: return null) }.getOrNull() ?: return null
    if (!uri.scheme.equals("https", true) || uri.rawUserInfo != null || uri.host == null ||
        uri.rawAuthority.endsWith(":") || uri.host.contains('%')) return null
    if (rootOnly && (uri.rawPath !in listOf("", "/") || uri.rawQuery != null || uri.rawFragment != null)) return null
    val port = when (uri.port) {
        -1, 443 -> ""
        in 1..65535 -> ":${uri.port}"
        else -> return null
    }
    return "https://${uri.host.lowercase()}$port"
}

fun server(input: String) = origin(input.trim(), true)
fun sameSite(site: String, url: String?) = site == origin(url, false)
