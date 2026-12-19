package exact.android

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

internal fun testOwnerGateCommands() {
    val owner = OwnerGate("commands")
    val seen = mutableListOf<Int>()
    val closed = CountDownLatch(1)
    val first = Runnable { seen.add(1) }
    try {
        check(owner.post(first))
        owner.execute { seen.add(2) }
        check(owner.post { seen.add(3) })
    } finally {
        owner.close {
            seen.add(4)
            closed.countDown()
        }
    }
    check(!owner.post(first))
    check(owner.submitSync { 5 } == null)
    check(closed.await(5, TimeUnit.SECONDS))
    requireHybridEquals(listOf(1, 2, 3, 4), seen, "owner commands before teardown")
}

// JNI looks these methods up by name. R8 sees no caller in a plain app.
internal fun testMeasurementKeepRules(source: String) {
    val rules = source.lineSequence().joinToString(" ") { it.substringBefore('#') }
    fun checkMethod(owner: Class<*>, name: String) {
        val method = owner.declaredMethods.single { it.name == name }
        val arguments = method.parameterTypes.joinToString { it.typeName }
        val signature = "public void $name($arguments);"
        val members = rules.substringAfter("class ${owner.name} {", "").substringBefore('}')
        requireHybridTrue(signature.filterNot(Char::isWhitespace) in members.filterNot(Char::isWhitespace)) {
            "R8 must keep $signature in ${owner.name}"
        }
    }
    checkMethod(TextMeasurer::class.java, "measure")
    checkMethod(PlanTextMeasurer::class.java, "measureRuns")
}
