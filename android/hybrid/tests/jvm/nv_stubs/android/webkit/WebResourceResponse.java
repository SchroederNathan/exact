package android.webkit;

import java.io.InputStream;
import java.util.Map;

public class WebResourceResponse {
    private final InputStream data;
    public InputStream getData() { return data; }
    private final int status;
    private final Map<String, String> headers;
    public Map<String, String> getResponseHeaders() { return headers; }
    public WebResourceResponse(String type, String encoding, int status, String reason, Map<String, String> headers, InputStream body) {
        this.data = body;
        this.status = status;
        this.headers = headers;
    }
    public int getStatusCode() { return status; }
}
