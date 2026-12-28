package io.github.nfs5vr;

import android.content.Context;
import android.util.Log;
import java.io.FileOutputStream;
import java.io.IOException;

/** The game, setup and update run in separate processes. Keep a lease through pause. */
final class GameLock {
    private GameLock() {}

    static FileOutputStream acquire(Context app) throws IOException {
        FileOutputStream file = app.openFileOutput("game.lock", Context.MODE_APPEND);
        try {
            if (file.getChannel().tryLock() != null) return file;
        } catch (IOException | RuntimeException e) {
            file.close();
            throw e;
        }
        file.close();
        return null;
    }

    static FileOutputStream enter(Context app) {
        try {
            return acquire(app);
        } catch (IOException | RuntimeException e) {
            Log.w("NFS5VR", "Cannot acquire data lock", e);
            return null;
        }
    }

    static void leave(FileOutputStream file) {
        if (file != null) try {
            file.close();
        } catch (IOException e) {
            Log.w("NFS5VR", "Cannot close data lock", e);
        }
    }
}
