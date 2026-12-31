# Opt-in R8 keep rules for APKs that ship compiled app code (`app.rs`, LLP 1279, P9).
-keep class exact.android.AppCodeNative {
    public static native <methods>;
}
-keep class exact.android.LibraryHttpNative {
    public static native <methods>;
}
-keep class exact.android.LibrarySocketsNative {
    public static native <methods>;
}
-keep class exact.android.LibraryServicesNative {
    public static native <methods>;
}
-keep class exact.android.LibraryServicesHost {
    public byte[] call(int, long, long, byte[]);
}
-keep class exact.android.LibraryBackgroundService {
    public <init>();
}
-keep class exact.android.LibraryTransferService {
    public <init>();
}
-keep class exact.android.LibraryTransferManager {
    public byte[] start(java.nio.ByteBuffer);
    public byte[] list();
    public byte[] status(java.lang.String);
    public boolean cancel(java.lang.String);
    public boolean forget(java.lang.String);
    public void close();
}
-keep class exact.android.LibraryTransferOpener {
    public exact.android.LibraryTransferManager openTransfers(long, java.lang.String);
}
-keep class exact.android.LibraryHttpFactory {
    public exact.android.LibraryHttpPool open(long);
    public java.lang.String dataDir();
    public java.lang.String cachesDir();
}
-keep interface exact.android.LibraryHttpPool {
    public void start(long, java.nio.ByteBuffer, int, java.nio.ByteBuffer, long, long, int, java.nio.ByteBuffer, int, long, boolean);
    public void readNext(long);
    public void pushBody(long, java.nio.ByteBuffer, boolean);
    public void cancel(long);
    public void close();
}
-keepclassmembers class * implements exact.android.LibraryHttpPool {
    public void start(long, java.nio.ByteBuffer, int, java.nio.ByteBuffer, long, long, int, java.nio.ByteBuffer, int, long, boolean);
    public void readNext(long);
    public void pushBody(long, java.nio.ByteBuffer, boolean);
    public void cancel(long);
    public void close();
}
-keep class exact.android.LibrarySocketsFactory {
    public exact.android.LibrarySocketsPool open(long);
}
-keep interface exact.android.LibrarySocketsPool {
    public void connect(long, java.nio.ByteBuffer);
    public void send(long, long, int, java.nio.ByteBuffer);
    public void read(long, int);
    public void closeSocket(long, int, java.lang.String);
    public void dropSocket(long);
    public void close();
}
-keepclassmembers class * implements exact.android.LibrarySocketsPool {
    public void connect(long, java.nio.ByteBuffer);
    public void send(long, long, int, java.nio.ByteBuffer);
    public void read(long, int);
    public void closeSocket(long, int, java.lang.String);
    public void dropSocket(long);
    public void close();
}
-keep class exact.android.AppHttpNative {
    public static native <methods>;
}
-keep class exact.android.AppHttpClient {
    public byte[] step(int, long, java.nio.ByteBuffer);
}
