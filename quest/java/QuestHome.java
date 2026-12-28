package io.github.nfs5vr;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Bundle;
import android.view.Gravity;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.TextView;
import java.io.File;
import java.io.FileOutputStream;
import java.util.Locale;

/** The headset panel owns file selection, release checks and Android confirmation. */
public final class QuestHome extends Activity {
    private static final int MUTED = 0xffb6c5d4, WHITE = Color.WHITE, ACCENT = 0xffffcf65;
    private final boolean ru = "ru".equals(Locale.getDefault().getLanguage());
    private final Runnable refresh = this::render;
    private LinearLayout column;
    private String version = "", notice;
    private boolean resumed;
    // A manual update check or a failed handoff stays on the panel.
    private boolean autoPlay;
    private int waitForSetup;

    static File disc(Context app) {
        File internal = imageIn(app.getFilesDir());
        return internal != null ? internal : imageIn(app.getExternalFilesDir(null));
    }

    private static File imageIn(File root) {
        if (root == null) return null;
        File[] images = new File(root, "disc").listFiles(f -> {
            String name = f.getName().toLowerCase(Locale.ROOT);
            return f.isFile() && (name.endsWith(".iso") || name.endsWith(".bin"));
        });
        return images != null && images.length == 1 ? images[0] : null;
    }

    static boolean ready(Context app) {
        return GameData.ready(app.getExternalFilesDir(null), app.getFilesDir());
    }

    private String tr(String en, String russian) { return ru ? russian : en; }
    private int dp(int n) { return Math.round(n * getResources().getDisplayMetrics().density); }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        try {
            version = "v" + getPackageManager().getPackageInfo(getPackageName(), 0).versionName;
        } catch (PackageManager.NameNotFoundException ignored) {}
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setBackground(new GradientDrawable(GradientDrawable.Orientation.TL_BR,
                new int[]{0xff1f2c3c, 0xff10151e, 0xff111722}));
        column = new LinearLayout(this);
        column.setOrientation(LinearLayout.VERTICAL);
        column.setGravity(Gravity.CENTER_VERTICAL);
        column.setPadding(dp(36), dp(22), dp(36), dp(22));
        scroll.addView(column);
        setContentView(scroll);
        if (state == null || state.getBoolean("autoPlay")) beginLaunch(getIntent());
    }

    private void beginLaunch(Intent intent) {
        if (AppUpdate.current != null && AppUpdate.current.manual) return;
        autoPlay = !intent.getBooleanExtra("showLauncher", false);
        if (autoPlay && AppUpdate.current == null && AppUpdate.automatic(this))
            AppUpdate.current = new AppUpdate(this, false);
    }

    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        beginLaunch(intent);
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        state.putBoolean("autoPlay", autoPlay);
        super.onSaveInstanceState(state);
    }

    @Override protected void onResume() {
        super.onResume();
        resumed = true;
        render();
    }

    @Override protected void onPause() {
        resumed = false;
        column.removeCallbacks(refresh);
        if (AppUpdate.current != null && AppUpdate.current.refresh == refresh)
            AppUpdate.current.refresh = null;
        super.onPause();
    }

    @Override public void onBackPressed() {
        if (AppUpdate.current != null) {
            autoPlay = false;
            AppUpdate.current.dismiss(false);
        }
        else super.onBackPressed();
    }

    private TextView text(String label, int size, int colour) {
        TextView view = new TextView(this);
        view.setText(label);
        view.setTextColor(colour);
        view.setTextSize(size);
        view.setPadding(0, dp(3), 0, dp(5));
        column.addView(view);
        return view;
    }

    private LinearLayout row() {
        LinearLayout line = new LinearLayout(this);
        line.setOrientation(LinearLayout.HORIZONTAL);
        line.setGravity(Gravity.CENTER_VERTICAL);
        column.addView(line);
        return line;
    }

    private void action(LinearLayout row, String title, boolean primary, Runnable click) {
        Button button = new Button(this);
        button.setText(title);
        button.setAllCaps(false);
        button.setTextSize(16);
        button.setTypeface(Typeface.DEFAULT_BOLD);
        button.setTextColor(WHITE);
        button.setBackgroundTintList(android.content.res.ColorStateList.valueOf(primary ? 0xffb82535 : 0xff314156));
        button.setMinHeight(dp(52));
        button.setOnClickListener(v -> click.run());
        row.addView(button, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
    }

    private void launchGame() {
        if (isFinishing()) return;
        autoPlay = false;
        Intent game = new Intent(this, QuestRace.class)
                .setAction(Intent.ACTION_MAIN)
                .addCategory("com.oculus.intent.category.VR")
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .putExtra("fromLauncher", true);
        try {
            startActivity(game);
        } catch (ActivityNotFoundException | SecurityException e) {
            android.util.Log.e("NFS5VR", "Cannot start QuestRace", e);
            notice = tr("Unable to start VR. Try again.", "Не удалось запустить VR. Попробуйте ещё раз.");
            render();
            return;
        }
        // QuestRace has its own task affinity. Remove the 2D panel now so
        // quitting VR cannot uncover it. Never remove another app's task.
        if (isTaskRoot()) finishAndRemoveTask();
        else finish();
    }

    private void setup(String source) {
        notice = null;
        // After first installation the same check will distinguish success from cancellation.
        autoPlay = !ready(this);
        startActivity(new Intent(this, QuestInstall.class).putExtra("source", source));
    }

    private void render() {
        if (!resumed || isFinishing()) return;
        column.removeAllViews();
        text("NFS5 VR     " + version, 26, WHITE).setTypeface(Typeface.DEFAULT, Typeface.BOLD_ITALIC);
        AppUpdate update = AppUpdate.current;
        if (update != null) {
            if (update.manual) autoPlay = false;
            update.refresh = refresh;
            if (update.phase != AppUpdate.Phase.CONTINUE) {
                showUpdate(update);
                return;
            }
            if (update.manual && update.release == null) notice = update.checkFailed
                    ? tr("Unable to check for releases.", "Не удалось проверить обновления.")
                    : tr("No newer release found.", "Новых версий нет.");
            update.refresh = null;
            AppUpdate.current = null;
        }
        FileOutputStream lock = GameLock.enter(this);
        boolean busy = lock == null;
        GameLock.leave(lock);
        // Android can resume us before the installer has reached onDestroy.
        if (autoPlay && busy && waitForSetup++ < 10) {
            column.postDelayed(refresh, 100);
            return;
        }
        waitForSetup = 0;
        boolean installed = ready(this);
        if (autoPlay && installed && !busy) {
            launchGame();
            return;
        }
        autoPlay = false;
        if (installed) {
            text(tr("Game files ready", "Игра установлена"), 16, ACCENT);
            action(row(), tr("Play", "Играть"), true, () -> {
                if (!ready(this)) { render(); return; }
                launchGame();
            });
        }
        if (busy) {
            text(tr("Close the game before importing or updating.",
                    "Завершите игру перед импортом или обновлением."), 15, MUTED);
            return;
        }
        text(installed ? tr("Add game files", "Дополнить ресурсы") :
                tr("Install your PC copy", "Установить свою копию игры"), 19, WHITE)
                .setTypeface(Typeface.DEFAULT_BOLD);
        text(tr("Select a folder with GameData and FEData, a ZIP or a disc image. For BIN/CUE, choose the BIN file. Extract RAR first.",
                "Выберите папку с GameData и FEData, ZIP или образ диска. Для BIN/CUE выберите BIN. Сначала распакуйте RAR."), 15, MUTED);
        LinearLayout choices = row();
        action(choices, tr("Installed game", "Папка игры"), false, () -> setup("folder"));
        action(choices, tr("ISO, BIN or ZIP", "ISO, BIN или ZIP"), false, () -> setup("file"));
        File disc = disc(this);
        if (disc != null) action(row(), tr("Import ", "Импортировать ") + disc.getName(), !installed, () -> setup("disc"));
        LinearLayout other = row();
        action(other, tr("Transfer over Wi-Fi", "Передать по Wi-Fi"), false, () -> setup("receive"));
        action(other, tr("Check for updates", "Проверить обновления"), false, () -> {
            notice = null;
            AppUpdate.current = new AppUpdate(this, true);
            render();
        });
        if (notice != null) text(notice, 15, ACCENT);
    }

    private void showUpdate(AppUpdate update) {
        String label;
        switch (update.phase) {
            case OFFER:
                text(tr("New version available", "Доступна новая версия"), 22, ACCENT);
                text("NFS5 VR   v" + update.release.version + "    ·    " +
                        ((update.release.size + 1048575) / 1048576) + " MB", 18, WHITE);
                action(row(), tr("Update", "Обновить"), true, update::download);
                LinearLayout choices = row();
                action(choices, tr("Later", "Позже"), false, () -> update.dismiss(false));
                action(choices, tr("Skip version", "Пропустить версию"), false, () -> update.dismiss(true));
                return;
            case FAILED:
                text(tr("Update failed. Your installation is unchanged.",
                        "Не удалось обновить. Текущая версия сохранена."), 18, ACCENT);
                action(row(), tr("Continue", "Продолжить"), true, () -> update.dismiss(false));
                return;
            case DOWNLOADING:
                label = tr("Downloading", "Загрузка") + "   " + update.percent + "%";
                break;
            case INSTALLING:
                label = tr("Confirm installation in the system dialog.", "Подтвердите установку в системном окне.");
                break;
            default:
                label = tr("Checking for updates…", "Проверка обновлений…");
        }
        text(label, 18, WHITE);
        ProgressBar progress = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        progress.setIndeterminate(update.phase != AppUpdate.Phase.DOWNLOADING);
        progress.setProgress(update.percent);
        column.addView(progress);
        if (!update.staging()) action(row(), tr("Cancel", "Отмена"), false, () -> {
            autoPlay = false;
            update.dismiss(false);
        });
        update.confirm(this);
    }
}
