package com.flowbase.mobile

fun main() {
    val host = HostState()
    check(host.online == null && host.networkSeq == 0L)
    host.network(10L); host.network(10L)
    check(host.networkSeq == 1L && host.online == true)
    host.network(11L); host.lost(10L)
    check(host.online == true && host.networkSeq == 2L)
    host.lost(11L); check(host.online == false && host.networkSeq == 3L)
    host.trim(20); check(host.pressure == Pressure.NONE)
    host.trim(10); val first = host.pressureSeq
    host.trim(80); host.trim(5); host.ack(first)
    check(host.pressure == Pressure.CRITICAL)
    host.ack(host.pressureSeq); check(host.pressure == Pressure.NONE)
    host.trim(5); check(host.pressure == Pressure.MODERATE)
    host.trim(40); check(host.pressure == Pressure.HIGH)
    println("host state tests passed")
}
