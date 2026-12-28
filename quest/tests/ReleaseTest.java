package io.github.nfs5vr;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.MessageDigest;
import org.json.JSONArray;
import org.json.JSONObject;

/** Offline fixtures exercise the actual GitHub parser and APK verification stream. */
public final class ReleaseTest {
    private static final String NAME = "NFS5-VR-v0.10.0-arm64-v8a.apk";
    private static final String URL = "https://github.com/zobnin/nfs5-vr/releases/download/v0.10.0/" + NAME;
    private static final byte[] DATA = "fixture".getBytes(StandardCharsets.UTF_8);
    private static final JSONObject APK = new JSONObject().put("name", NAME).put("size", DATA.length);
    private static final JSONArray ASSETS = new JSONArray().put(APK);
    private static final JSONObject META = new JSONObject().put("tag_name", "v0.10.0").put("assets", ASSETS);
    private static String sha;
    private static byte[] body = DATA;

    private static void check(boolean test) {
        if (!test) throw new AssertionError(META);
    }

    private static GitHubRelease find(String installed, String skip) throws Exception {
        return GitHubRelease.latest((url, timeout) -> {
            check(timeout > 0);
            if (url.equals("https://api.github.com/repos/zobnin/nfs5-vr/releases/latest"))
                return new ByteArrayInputStream(META.toString().getBytes(StandardCharsets.UTF_8));
            if (url.equals(URL + ".sha256"))
                return new ByteArrayInputStream((sha + "  " + NAME).getBytes(StandardCharsets.UTF_8));
            check(url.equals(URL));
            return new ByteArrayInputStream(body);
        }, installed, skip, 1000);
    }

    public static void main(String[] args) throws Exception {
        StringBuilder value = new StringBuilder();
        for (byte b : MessageDigest.getInstance("SHA-256").digest(DATA)) value.append(String.format("%02x", b));
        sha = value.toString();
        check(find("0.4.0", "") == null);
        APK.put("digest", "sha256:" + sha);
        check(find("0.9.0", "") != null);
        check(find("0.10.0", "") == null);
        check(find("1.0.0", "") == null);
        check(find("0.4.0", "0.10.0") == null);
        for (String flag : new String[]{"draft", "prerelease"}) {
            META.put(flag, true);
            check(find("0.4.0", "") == null);
            META.remove(flag);
        }
        APK.put("name", "Other.apk");
        check(find("0.4.0", "") == null);
        APK.put("name", NAME);
        APK.put("size", Long.MAX_VALUE);
        check(find("0.4.0", "") == null);
        APK.put("size", DATA.length);
        File temp = File.createTempFile("nfs5-update-test-", ".apk");
        try {
            for (int pass = 0; pass < 2; pass++) {
                GitHubRelease release = find("0.4.0", "");
                int[] percent = {0};
                body = DATA;
                release.download(temp, v -> percent[0] = v);
                check(percent[0] == 100 && java.util.Arrays.equals(Files.readAllBytes(temp.toPath()), DATA));
                for (byte[] wrong : new byte[][]{new byte[1], new byte[DATA.length], new byte[DATA.length+1]}) {
                    body = wrong;
                    try {
                        release.download(temp, v -> {});
                        throw new AssertionError("accepted an invalid APK");
                    } catch (IOException expected) {}
                }
                APK.remove("digest");
                ASSETS.put(new JSONObject().put("name", NAME + ".sha256"));
            }
        } finally {
            Files.deleteIfExists(temp.toPath());
        }
        System.out.println("OK: release selection, SHA-256 and progress, rejected bad sizes and tampering");
    }
}
