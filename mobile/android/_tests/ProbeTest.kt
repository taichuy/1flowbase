package com.flowbase.mobile

fun main() {
    val valid = """{"data":{"login_entries":[]}}"""
    check(classifyProbeResponse(200, valid) == ProbeStatus.REACHABLE)
    for (body in listOf(null, "", "<html>", "{}", """{"data":{"login_entries":{}}}""", valid + "x")) {
        check(classifyProbeResponse(200, body) == ProbeStatus.INVALID_SERVER) { "$body" }
    }
    for (code in listOf(500, 502, 503, 504, 599)) {
        check(classifyProbeResponse(code, null) == ProbeStatus.SERVER_ERROR) { "$code" }
    }
    for (code in listOf(201, 302, 404, 499, 600)) {
        check(classifyProbeResponse(code, valid) == ProbeStatus.INVALID_SERVER) { "$code" }
    }
    println("17 probe cases passed")
}
