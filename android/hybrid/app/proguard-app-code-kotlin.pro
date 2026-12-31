# Opt-in R8 keep rules for APKs that ship Kotlin compiled app code (`app.kt`, LLP 1279, P9).
# The JNI shim (`exact_kotlin_app.c`) looks up these classes and methods by name across JNI.
-keep class exact.app.JniBridge {
    private static native void nativeWake(long, long, long);
    private static exact.app.JniSession openWithLoader(java.lang.String, java.lang.ClassLoader, long, long, long);
}
-keep class exact.app.JniSession {
    private java.nio.ByteBuffer turn(java.nio.ByteBuffer, long[], java.nio.ByteBuffer[]);
    private void release();
    private void close();
}
-keep class ExactAppEntry {
    public <init>(boolean);
    public static byte[] encodedExports();
}
-keep class ExactDirectBridge {
    public static *;
}
-keep class exact.app.ExactCoroutinesBridge {
    public <init>();
}
