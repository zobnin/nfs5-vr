package io.github.nfs5vr;

import java.io.DataInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;

/** Cheap preflight before creating an SDL/Vulkan session. Matches nfs-transfer's dataset validator. */
final class GameData {
    private GameData() {}

    static boolean ready(File external, File internal) {
        // Keep the same precedence as SDL_main in android.rs, including partial external installs.
        File game = external == null ? null : new File(external, "game");
        if (game == null || !new File(game, "GameData").isDirectory()) game = new File(internal, "game");
        return valid(game);
    }

    private enum Header { NONE, SHPI, REFPACK, TEXTURE, LOCH, MAD }

    static boolean valid(File game) {
        return check(game, "GameData/Render/common.fsh", 1000, Header.SHPI)
            && check(game, "GameData/CarModel/carcmn.fsh", 1000, Header.SHPI)
            && check(game, "GameData/CarModel/993.crp", 1000, Header.REFPACK)
            && check(game, "GameData/CarModel/993.tpg", 100, Header.NONE)
            && check(game, "GameData/Track/alps.crp", 1000, Header.REFPACK)
            && check(game, "GameData/Track/alps.fsh", 1000, Header.TEXTURE)
            && check(game, "GameData/Track/alps.edg", 100, Header.NONE)
            && check(game, "GameData/Simulation/CarData/356Acabrio13.sim", 100, Header.NONE)
            && check(game, "GameData/Simulation/AI/TRAFCFG.DAT", 16, Header.NONE)
            && check(game, "GameData/Sounds/356Acabrio13.spl", 16, Header.NONE)
            && check(game, "FEData/Data/nfs5.car", 1000, Header.NONE)
            && check(game, "FEData/Data/NFS5.CRP", 1000, Header.NONE)
            && check(game, "FEData/Locale/festrings.loc", 1000, Header.LOCH)
            && check(game, "FEData/Layouts/Audio.lay", 16, Header.NONE)
            && check(game, "FEData/Movies/ch1.mad", 1000, Header.MAD);
    }

    private static boolean check(File game, String path, long minimum, Header header) {
        File file = new File(game, path);
        // The importer normalizes directory names but preserves the CD's filename case.
        if (!file.exists()) {
            File dir = file.getParentFile();
            String name = file.getName();
            String[] matches = dir.list((parent, entry) -> name.equalsIgnoreCase(entry));
            if (matches == null || matches.length == 0) return header == Header.MAD;
            file = new File(dir, matches[0]);
        }
        if (!file.isFile() || file.length() < minimum) return false;
        try (DataInputStream input = new DataInputStream(new FileInputStream(file))) {
            int tag = input.readInt();
            boolean refPack = (tag & 0x7eff0000) == 0x10fb0000;
            switch (header) {
                case SHPI: return tag == 0x53485049;
                case REFPACK: return refPack;
                case TEXTURE: return refPack || tag == 0x53485049;
                case LOCH: return tag == 0x4c4f4348;
                case MAD: return tag == 0x4d41446b;
                default: return true;
            }
        } catch (IOException e) {
            return false;
        }
    }
}
