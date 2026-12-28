package io.github.nfs5vr;

import android.os.Bundle;
import com.fussraider.openunleashed.UnleashedActivity;
import java.io.File;
import java.io.FileOutputStream;

/** Private setup-only process. Use the same validated, staged importer as desktop. */
public final class QuestInstall extends UnleashedActivity {
    private FileOutputStream lock;

    @Override protected void onCreate(Bundle state) {
        lock = GameLock.enter(this);
        setenv("NFS_ARGS", "--setup");
        setenv("NFS5_QUEST_INSTALL", "1");
        setenv("NFS_SETUP_AUTO", "");
        String mode = getIntent().getStringExtra("source");
        if (lock != null && state == null) {
            if ("disc".equals(mode)) {
                File image = QuestHome.disc(this);
                if (image != null) setenv("NFS_SETUP_AUTO", "import:" + image.getAbsolutePath());
            } else if ("folder".equals(mode) || "file".equals(mode) || "receive".equals(mode)) {
                setenv("NFS_SETUP_AUTO", mode);
            }
        }
        super.onCreate(state);
        if (lock == null) finish();
    }

    @Override protected void onDestroy() {
        super.onDestroy();
        GameLock.leave(lock);
    }
}
