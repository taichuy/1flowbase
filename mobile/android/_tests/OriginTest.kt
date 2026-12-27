package com.flowbase.mobile

fun main() {
    check(server(" HTTPS://Flow.Example:443/ ") == "https://flow.example")
    check(server("https://192.168.0.9:8443") == "https://192.168.0.9:8443")
    check(server("flow.example:8443") == "https://flow.example:8443")
    check(server(" HTTP://Flow.Example:80/ ") == "http://flow.example")
    check(server("http://192.168.0.9:3100") == "http://192.168.0.9:3100")
    check(server("http://example.com:443") == "http://example.com:443")
    check(sameSite("http://flow.example", "http://flow.example:80/me"))
    check(!sameSite("http://flow.example", "https://flow.example/me"))
    for (bad in listOf("http://a@b", "http://a/path", "ftp://a", "https://a@b", "https://a/b", "https://a?x", "https://a#x",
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
