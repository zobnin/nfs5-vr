package io.github.nfs5vr;

import java.io.File;
import java.io.RandomAccessFile;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Comparator;
import java.util.stream.Stream;

/** Run with an optional installed game path. Only the temporary fixtures are modified. */
public final class GameDataTest {
    private static void check(boolean ok) {
        if (!ok) throw new AssertionError("Unexpected installation status");
    }

    private static void write(File root, String path, int header, int bytes) throws Exception {
        File target = new File(root, path);
        target.getParentFile().mkdirs();
        try (RandomAccessFile out = new RandomAccessFile(target, "rw")) {
            out.writeInt(header);
            out.setLength(bytes);
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length > 0) check(GameData.valid(new File(args[0])));
        Path tmp = Files.createTempDirectory("nfs5-ready-");
        try {
            File internal = tmp.resolve("internal").toFile();
            File external = tmp.resolve("external").toFile();
            File game = new File(internal, "game");
            for (String folder : new String[]{"GameData/Track", "GameData/CarModel", "FEData/Locale"})
                new File(game, folder).mkdirs();
            check(!GameData.ready(external, internal));
            for (String path : new String[]{"GameData/Simulation/CarData/356Acabrio13.sim",
                    "GameData/Simulation/AI/TRAFCFG.DAT", "GameData/Sounds/356Acabrio13.spl",
                    "GameData/CarModel/993.tpg", "GameData/Track/alps.edg", "FEData/Data/nfs5.car",
                    "FEData/Data/NFS5.CRP", "FEData/Layouts/Audio.lay"}) write(game, path, 0, 1024);
            for (String path : new String[]{"GameData/Render/common.fsh", "GameData/CarModel/carcmn.fsh"})
                write(game, path, 0x53485049, 1024);
            write(game, "GameData/Track/ALPS.CRP", 0x90fb0000, 1024);
            write(game, "GameData/Track/alps.fsh", 0x11fb0000, 1024);
            write(game, "GameData/CarModel/993.crp", 0x10fb0000, 1024);
            String locale = "FEData/Locale/festrings.loc";
            check(!GameData.ready(null, internal));
            write(game, locale, 0x4c4f4348, 16);
            check(!GameData.ready(null, internal));
            write(game, locale, 0, 1024);
            check(!GameData.ready(null, internal));
            write(game, locale, 0x4c4f4348, 1024);
            check(GameData.ready(external, internal));
            write(game, "FEData/Movies/ch1.mad", 0, 1024);
            check(!GameData.ready(external, internal));
            write(game, "FEData/Movies/ch1.mad", 0x4d41446b, 1024);
            check(GameData.ready(external, internal));
            new File(external, "game/GameData").mkdirs();
            check(!GameData.ready(external, internal));
            check(GameData.ready(internal, external));
            System.out.println("OK: complete, trimmed, partial and corrupt installs, storage priority and filename case");
        } finally {
            try (Stream<Path> files = Files.walk(tmp)) {
                files.sorted(Comparator.reverseOrder()).forEach(p -> p.toFile().delete());
            }
        }
    }
}
