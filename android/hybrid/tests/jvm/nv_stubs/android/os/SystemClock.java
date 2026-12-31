package android.os;

public final class SystemClock {
    private static long elapsed;
    public static long elapsedRealtime() { return elapsed; }
    public static void setElapsedRealtimeForTest(long ms) { elapsed = ms; }
    private static long now = 1000L;
    public static long uptimeMillis() { return now; }
    public static void setUptimeMillisForTest(long ms) { now = ms; }
}
