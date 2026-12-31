package com.literust.browser;

import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicReference;

/** In-process HTTP origin. Never resolves a name, proxies a request, or contacts another host. */
final class LocalPages implements AutoCloseable {
    final String nonce;
    final int port;
    private final ServerSocket listener;
    private final Thread thread;
    private final Map<String, Integer> hits = new HashMap<>();
    private final AtomicReference<Throwable> failure = new AtomicReference<>();

    LocalPages() throws IOException { this(UUID.randomUUID().toString(), 0); }

    LocalPages(String nonce, int port) throws IOException {
        if (nonce == null || !UUID.fromString(nonce).toString().equals(nonce) ||
                (port != 0 && (port < 1024 || port > 65535))) {
            throw new IllegalArgumentException("Bad fixture address");
        }
        this.nonce = nonce;
        listener = new ServerSocket();
        listener.setReuseAddress(true); // A new process must be able to reopen this test origin.
        listener.bind(new InetSocketAddress(InetAddress.getByAddress(new byte[]{127, 0, 0, 1}), port));
        this.port = listener.getLocalPort();
        thread = new Thread(this::serve, "LiteRust-loopback-test");
        thread.setDaemon(true);
        thread.start();
    }

    String path(String page) { return "/" + nonce + "/" + page; }
    String url(String page) { return "http://127.0.0.1:" + port + path(page); }
    String title(String page) { return "Fixture " + page + " " + nonce; }
    String marker(String page) { return "document:" + nonce + ":" + page; }
    synchronized int hits(String page) { return hits.getOrDefault(path(page), 0); }

    private void serve() {
        try {
            while (!listener.isClosed()) {
                try (Socket client = listener.accept()) {
                    client.setSoTimeout(1200);
                    byte[] header = new byte[16384];
                    InputStream in = client.getInputStream();
                    int used = 0;
                    while (used < header.length) {
                        int value = in.read();
                        if (value == -1) break;
                        header[used++] = (byte)value;
                        if (used >= 4 && header[used-4] == 13 && header[used-3] == 10 &&
                                header[used-2] == 13 && header[used-1] == 10) break;
                    }
                    String request = new String(header, 0, used, StandardCharsets.US_ASCII);
                    String[] first = request.split("\r\n", 2)[0].split(" ", 3);
                    if (first.length != 3 || !first[0].equals("GET") || !first[1].startsWith("/")) continue;
                    String target = first[1];
                    synchronized(this) { hits.put(target, hits.getOrDefault(target, 0) + 1); }
                    String status = "404 Not Found", html = "missing";
                    for (String page : new String[]{"a", "b", "c"}) {
                        if (!target.equals(path(page))) continue;
                        status = "200 OK";
                        html = "<!doctype html><meta name=viewport content='width=device-width,initial-scale=1'>" +
                                "<title>" + title(page) + "</title><p id=marker>" + marker(page) + "</p>" +
                                "<a id=next style='display:inline-block;padding:16px' href='" + path("b") + "'>Next fixture page</a>";
                    }
                    byte[] body = html.getBytes(StandardCharsets.UTF_8);
                    OutputStream out = client.getOutputStream();
                    out.write(("HTTP/1.1 " + status + "\r\nContent-Type: text/html; charset=utf-8\r\n" +
                            "Cache-Control: no-store\r\nContent-Length: " + body.length +
                            "\r\nConnection: close\r\n\r\n").getBytes(StandardCharsets.US_ASCII));
                    out.write(body); out.flush();
                } catch (SocketTimeoutException ignored) {
                    // Chromium may preconnect and never send an HTTP request.
                } catch (SocketException e) {
                    // WebView can cancel favicon/prefetch connections on navigation.
                    if (!listener.isClosed() && listener.isBound()) continue;
                    if (!listener.isClosed()) throw e;
                }
            }
        } catch (Throwable t) {
            if (!listener.isClosed()) failure.compareAndSet(null, t);
        }
    }

    @Override public void close() throws Exception {
        listener.close();
        thread.join(5000);
        if (thread.isAlive()) throw new AssertionError("Local fixture did not stop");
        if (failure.get() != null) throw new AssertionError("Local HTTP fixture failed", failure.get());
    }
}
