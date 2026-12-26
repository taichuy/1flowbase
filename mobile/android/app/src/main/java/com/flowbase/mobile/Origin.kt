package com.flowbase.mobile

import java.net.URI

private fun origin(url: String?, rootOnly: Boolean): String? {
    val uri = runCatching { URI(url ?: return null) }.getOrNull() ?: return null
    val scheme = uri.scheme?.lowercase() ?: return null
    if (scheme !in listOf("http", "https") || uri.rawUserInfo != null || uri.host == null ||
        uri.rawAuthority.endsWith(":") || uri.host.contains('%')) return null
    if (rootOnly && (uri.rawPath !in listOf("", "/") || uri.rawQuery != null || uri.rawFragment != null)) return null
    val port = when (uri.port) {
        -1, (if (scheme == "https") 443 else 80) -> ""
        in 1..65535 -> ":${uri.port}"
        else -> return null
    }
    return "$scheme://${uri.host.lowercase()}$port"
}

fun server(input: String): String? {
    val address = input.trim()
    return origin(if (address.contains("://")) address else "https://$address", true)
}
fun sameSite(site: String, url: String?) = site == origin(url, false)
