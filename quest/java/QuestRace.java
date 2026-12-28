package io.github.nfs5vr;

import android.os.Bundle;
import com.fussraider.openunleashed.UnleashedActivity;

/** The only activity that starts the game. */
public final class QuestRace extends UnleashedActivity {
    private java.io.FileOutputStream lock;

    @Override protected void onDestroy() {
        super.onDestroy();
        GameLock.leave(lock);
    }

    @Override protected void onCreate(Bundle state) {
        // Horizon can start the VR category directly, bypassing the launcher.
        boolean openHome = !getIntent().getBooleanExtra("fromLauncher", false) || !QuestHome.ready(this);
        if (!openHome) lock = GameLock.enter(this);
        setenv("NFS_ARGS", "--fe=gamesetup nointromovies=1");
        setenv("NFS_VIEW", "1");
        setenv("NFS5_HEADSET", android.os.Build.MODEL);
        setenv("NFS_CAMERA", "3");
        setenv("NFS_RENDER_THREAD", "0");
        setenv("NFS_FE_REDRAW_ALWAYS", "1");
        setenv("NFS5_VR", "1");
        super.onCreate(state);
        if (lock == null) {
            // A failed handoff (data removed or lock taken) must not retry in a loop.
            startActivity(new android.content.Intent(this, QuestHome.class)
                    .putExtra("showLauncher", getIntent().getBooleanExtra("fromLauncher", false))
                    .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK | android.content.Intent.FLAG_ACTIVITY_CLEAR_TOP));
            finish();
        }
    }
}
