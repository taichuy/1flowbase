package com.flowbase.mobile

fun main() {
    check(server(" HTTPS://Flow.Example:443/ ") == "https://flow.example")
    check(server("https://192.168.0.9:8443") == "https://192.168.0.9:8443")
    for (bad in listOf("http://flow.example", "https://a@b", "https://a/b", "https://a?x", "https://a#x",
        "https://a:65536", "https://a:0", "https://a\\@b", "https://a%2fb", "https://a:", "javascript:alert(1)")) {
        check(server(bad) == null) { bad }
    }
    val host = "https://flow.example"
    check(sameSite(host, "$host:443/workspace/pages/1?x=2#tab"))
    for (url in listOf("$host.evil", "$host:8443", "$host@evil", "http://flow.example", "file:///tmp/x", null)) {
        check(!sameSite(host, url))
    }
    println("Origin boundaries passed")
}
