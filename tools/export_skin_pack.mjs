import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, realpathSync,
  renameSync, rmSync, writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const workspace = fileURLToPath(new URL('..', import.meta.url));
const archive = 'C:/Users/Cue/Desktop/桂/tank';
const destination = join(workspace, 'local_assets', 'skins', '4399_original');
const source = resolve(process.argv[2] ?? process.env.TANK_SWF_DIR ?? findSource());
const library = resolve(process.argv[3] ?? process.env.FFDEC_JAR ??
  [join(source, 'ffdec/ffdec.jar'), join(archive, 'ffdec/ffdec.jar')].find(existsSync) ??
  join(source, 'ffdec/ffdec.jar'));
const pixelsPerUnit = 4;

function findSource() {
  for (let dir = resolve(workspace); ; dir = dirname(dir)) {
    const local = join(dir, 'local_assets', 'flash_2laika');
    if (existsSync(join(local, 'TankTroublev40.swf'))) return local;
    if (dir === dirname(dir)) return archive;
  }
}

const crates = {
  laser: 'laser', frag: 'frag', gatling: 'gatling', homing: 'homing',
  elToro: 'el_toro', deathRay: 'death_ray', mine: 'mine', remote: 'remote',
};
const turrets = {
  1: 'bullet', 2: 'bullet_recoil', 3: 'bullet_recover',
  5: 'laser', 7: 'frag', 8: 'frag_recoil', 9: 'frag_recover_1',
  10: 'frag_recover_2', 11: 'frag_recover_3',
  13: 'gatling', 14: 'gatling_spin_2', 15: 'gatling_spin_3',
  17: 'homing', 18: 'homing_spent', 20: 'death_ray',
  33: 'el_toro', 35: 'mine', 37: 'remote', 38: 'remote_spent',
  41: 'unlabeled_frame_41',
};
for (let frame = 21; frame <= 31; frame++) {
  turrets[frame] = `death_ray_fire_${String(frame - 20).padStart(2, '0')}`;
}
const jobs = [];
function add(file, symbol, frame, mode, name) {
  jobs.push([file, symbol, frame, mode, name]);
}
add('tank', 'gameTank/base', 1, 'layers', 'tank/hull');
for (const [frame, name] of Object.entries(turrets)) {
  add('tank', 'gameTank/turret', frame, 'layers', `tank/turrets/${name}`);
}
add('tank', 'gameTank/turret', 43, 'plain', 'tank/turrets/untinted_frame_43');
add('tank', 'gameTank/turret', 40, 'plain', 'tank/turrets/unlabeled_frame_40');
for (const [label, name] of Object.entries(crates)) {
  add('crate', 'crate', label, 'plain', `crates/${name}`);
}
add('crate', 'crate', 1, 'crate', 'crates/crate');
add('crate', 'crate', 10, 'plain', 'crates/unlabeled_target');
add('crate', 'crate', 11, 'plain', 'crates/unlabeled_triangles');

for (const [name, symbol] of Object.entries({
  bullet: 'bullet', electric: 'electricbullet', frag: 'fragbomb',
  fragment: 'fragbombfragment', gatling: 'gatlingBullet',
})) {
  add('main', symbol, 1, 'plain', `projectiles/${name}`);
}
add('main', 'homingbullet', 1, 'layers', 'projectiles/homing');
add('main', 'rCMissile', 1, 'layers', 'projectiles/remote');
add('main', 'mine', 1, 'layers', 'projectiles/mine_idle');
add('main', 'mine', 2, 'layers', 'projectiles/mine_armed');
add('main', 'mine', 2, 'mineOff', 'projectiles/mine_armed_off');
add('main', 'scopeCircle', 1, 'plain', 'effects/scope_circle');
add('main', 'scopeCircle', 2, 'plain', 'effects/scope_circle_active');
add('main', 'scopeCross', 1, 'plain', 'effects/scope_cross');
add('tank', 'gameTank/turret', 33, 'horns', 'effects/el_toro');
for (const frame of [21, 26, 31]) {
  const suffix = String(frame - 20).padStart(2, '0');
  add('tank', 'gameTank/turret', frame, 'plain', `effects/death_ray_fire_${suffix}`);
}
add('main', '#403', 1, 'plain', 'ui/return_menu');
add('main', '#361', 1, 'art', 'ui/sound_muted');
add('main', '#361', 2, 'art', 'ui/sound_on');
add('main', '#287', 1, 'art', 'ui/settings_gear');
for (const [name, frame] of Object.entries({ idle: 1, scoff: 2, growl: 3, blink: 1 })) {
  add('laika', 'Laika', frame, name === 'blink' ? 'laikaBlink' : 'laika', `laika/${name}`);
}

// Run just FFDec's SWF reader and rasterizer. No player, ActionScript, or UI runs.
const javaSource = String.raw`
import com.jpexs.decompiler.flash.SWF;
import com.jpexs.decompiler.flash.exporters.commonshape.ExportRectangle;
import com.jpexs.decompiler.flash.exporters.commonshape.Matrix;
import com.jpexs.decompiler.flash.tags.DefineShape3Tag;
import com.jpexs.decompiler.flash.timeline.*;
import com.jpexs.decompiler.flash.types.*;
import java.awt.AlphaComposite;
import java.awt.image.BufferedImage;
import java.nio.file.*;
import java.util.*;
import java.util.function.Predicate;
import javax.imageio.ImageIO;

class ExportSkinPack {
    static Path output;
    static int step;
    static java.io.PrintWriter metadata;
    static java.io.PrintWriter placements;

    record Symbol(Timeline timeline, Matrix toRoot) {}

    static DepthState named(Frame frame, String name) {
        return frame.layers.values().stream().filter(d -> name.equals(d.instanceName))
            .findFirst().orElseThrow(() -> new IllegalStateException("Missing instance " + name));
    }

    static Symbol symbol(SWF swf, String path) {
        var names = path.split("/");
        var character = names[0].startsWith("#")
            ? swf.getCharacter(Integer.parseInt(names[0].substring(1)))
            : swf.getCharacterByExportName(names[0]);
        var timeline = ((Timelined) character).getTimeline();
        var matrix = new Matrix();
        for (int i = 1; i < names.length; i++) {
            var instance = named(timeline.getFrame(0), names[i]);
            matrix = matrix.concatenate(new Matrix(instance.getDrawingMatrix()));
            timeline = ((Timelined) instance.getCharacter()).getTimeline();
        }
        return new Symbol(timeline, matrix);
    }

    static RECT canvas(Symbol symbol) {
        var rect = new ExportRectangle(symbol.timeline.displayRect);
        var bounds = symbol.toRoot.transform(rect);
        // Align the raster to the symbol origin on the export pixel grid.
        int padding = 16 * step;
        return new RECT((int) Math.floor(bounds.xMin / step) * step - padding,
            (int) Math.ceil(bounds.xMax / step) * step + padding,
            (int) Math.floor(bounds.yMin / step) * step - padding,
            (int) Math.ceil(bounds.yMax / step) * step + padding);
    }

    static BufferedImage raster(Symbol symbol, Frame frame, RECT canvas, Predicate<DepthState> keep) {
        var original = frame.layers;
        frame.layers = new TreeMap<>(original);
        frame.layers.values().removeIf(keep.negate());
        try {
            // FFDec adds the canvas translation after the supplied transform. Apply
            // the placement after its zoom to keep compound symbol coordinates exact.
            var matrix = symbol.toRoot.clone();
            matrix.translateX *= 20.0 / step;
            matrix.translateY *= 20.0 / step;
            return SWF.frameToImageGet(symbol.timeline, frame.frame, 0, null, 0, canvas, matrix,
                null, null, 20.0 / step, true, 1).getBufferedImage();
        } finally {
            frame.layers = original;
        }
    }

    static Frame frame(Timeline timeline, String selector) {
        int index = Character.isDigit(selector.charAt(0))
            ? Integer.parseInt(selector) - 1 : timeline.getFrameWithLabel(selector);
        var frame = timeline.getFrame(index);
        if (frame == null || index < 0) throw new IllegalStateException("Missing frame " + selector);
        return frame;
    }

    static void write(BufferedImage image, RECT canvas, String name, String file,
                      Symbol symbol, int frame, DepthState background) throws Exception {
        write(image, canvas, name, file, symbol, frame, background, 0, 0);
    }

    static void write(BufferedImage image, RECT canvas, String name, String file,
                      Symbol symbol, int frame, DepthState background, double anchorX, double anchorY) throws Exception {
        int left = image.getWidth(), right = 0, top = image.getHeight(), bottom = 0;
        for (int y = 0; y < image.getHeight(); y++) {
            for (int x = 0; x < image.getWidth(); x++) {
                if (image.getRGB(x, y) >>> 24 == 0) continue;
                left = Math.min(left, x);
                top = Math.min(top, y);
                right = Math.max(right, x + 1);
                bottom = Math.max(bottom, y + 1);
            }
        }
        if (left >= right || top >= bottom) {
            if (name.endsWith("_underlay")) return;
            throw new IllegalStateException("Empty image " + name);
        }
        if (left == 0 || top == 0 || right == image.getWidth() || bottom == image.getHeight()) {
            throw new IllegalStateException("Raster touches canvas edge for " + name);
        }
        var png = output.resolve(name + ".png");
        Files.createDirectories(png.getParent());
        if (!ImageIO.write(image.getSubimage(left, top, right - left, bottom - top), "png", png.toFile())) {
            throw new java.io.IOException("No PNG writer for " + name);
        }
        var matrix = background == null ? new Matrix() : new Matrix(background.getDrawingMatrix());
        metadata.printf(Locale.ROOT, "%s\t%.12f\t%.12f\t%d\t%d\t%s\t%d\t%d\t%d\t%.12f\t%.12f\t%.12f\t%.12f%n",
            name + ".png", anchorX - canvas.Xmin / step - left, anchorY - canvas.Ymin / step - top,
            right - left, bottom - top, file, symbol.timeline.id, frame + 1,
            background == null ? 0 : background.characterId,
            matrix.scaleX, matrix.scaleY, matrix.translateX, matrix.translateY);
    }

    static BufferedImage laika(Symbol symbol, RECT canvas, int pose, boolean blink, Predicate<DepthState> keep) {
        var root = symbol.timeline.getFrame(0);
        var head = named(root, "head");
        var outline = named(root, "headOutline");
        var headFrame = ((Timelined) head.getCharacter()).getTimeline().getFrame(0);
        var outlineFrame = ((Timelined) outline.getCharacter()).getTimeline().getFrame(0);
        var previousHead = headFrame.layers;
        var previousOutline = outlineFrame.layers;
        try {
            headFrame.layers = new TreeMap<>(((Timelined) head.getCharacter()).getTimeline().getFrame(pose).layers);
            outlineFrame.layers = ((Timelined) outline.getCharacter()).getTimeline().getFrame(pose).layers;
            if (blink) headFrame.layers.remove(named(headFrame, "eye").depth);
            return raster(symbol, root, canvas, keep);
        } finally {
            headFrame.layers = previousHead;
            outlineFrame.layers = previousOutline;
        }
    }

    static void placement(String name, Matrix matrix) {
        placements.printf(Locale.ROOT, "%s\t%.16f\t%.16f\t%.16f\t%.16f\t%.16f\t%.16f%n",
            name, matrix.scaleX, matrix.rotateSkew0, matrix.rotateSkew1, matrix.scaleY,
            matrix.translateX, matrix.translateY);
    }

    static BufferedImage over(BufferedImage first, BufferedImage... layers) {
        var result = new BufferedImage(first.getWidth(), first.getHeight(), BufferedImage.TYPE_INT_ARGB_PRE);
        var graphics = result.createGraphics();
        graphics.drawImage(first, 0, 0, null);
        for (var layer : layers) graphics.drawImage(layer, 0, 0, null);
        graphics.dispose();
        return result;
    }

    static int pixelDifference(BufferedImage expected, BufferedImage actual) {
        var a = (int[]) expected.getRaster().getDataElements(0, 0, expected.getWidth(), expected.getHeight(), null);
        var b = (int[]) actual.getRaster().getDataElements(0, 0, actual.getWidth(), actual.getHeight(), null);
        int maxDifference = 0;
        for (int i = 0; i < a.length; i++) {
            for (int shift = 0; shift <= 24; shift += 8) {
                maxDifference = Math.max(maxDifference, Math.abs((a[i] >>> shift & 255) - (b[i] >>> shift & 255)));
            }
        }
        return maxDifference;
    }

    static void assertSamePixels(String name, BufferedImage expected, BufferedImage actual) {
        int difference = pixelDifference(expected, actual);
        if (difference > 2) throw new IllegalStateException(name + " pixel difference: " + difference);
    }

    static void laikaExports(SWF swf) throws Exception {
        var laika = symbol(swf, "Laika");
        var root = laika.timeline.getFrame(0);
        var head = named(root, "head");
        var outline = named(root, "headOutline");
        for (String name : new String[]{"head", "headOutline", "neckA", "neckB", "cylinder"}) {
            placement(name, new Matrix(named(root, name).getDrawingMatrix()));
        }
        var canvas = canvas(laika);
        Predicate<DepthState> isHead = d -> d == head || d == outline;
        var body = raster(laika, root, canvas, isHead.negate());
        write(body, canvas, "laika/body", "laika", laika, 0, null);

        // Use the body pixel grid to preserve antialiasing when the portrait is
        // placed back at the joint. The PNG anchor stores the subpixel translation.
        var joint = new Matrix(head.getDrawingMatrix());
        if (!joint.toTransform().equals(new Matrix(outline.getDrawingMatrix()).toTransform())
            || !joint.toTransform().equals(java.awt.geom.AffineTransform.getTranslateInstance(
                joint.translateX, joint.translateY))) {
            throw new IllegalStateException("Expected Laika head and outline to share a translation");
        }
        String[] poses = {"idle", "scoff", "growl", "blink"};
        for (int i = 0; i < poses.length; i++) {
            boolean blink = i == 3;
            int pose = blink ? 0 : i;
            var portrait = laika(laika, canvas, pose, blink, isHead);
            var complete = laika(laika, canvas, pose, blink, d -> true);
            assertSamePixels("Laika " + poses[i], complete, over(body, portrait));
            write(portrait, canvas, "laika/head_" + poses[i], "laika", laika, 0, null,
                joint.translateX / step, joint.translateY / step);
        }
    }

    static void horns(SWF swf, Symbol turret, Frame frame, RECT canvas, String name) throws Exception {
        var state = frame.layers.get(4);
        if (state == null || !(state.getCharacter() instanceof DefineShape3Tag shape) || state.characterId != 51) {
            throw new IllegalStateException("Unexpected El Toro shape");
        }
        var styles = shape.getShapes();
        var fills = styles.fillStyles.fillStyles;
        var lines = styles.lineStyles.lineStyles;
        if (fills.length != 2 || fills[0].fillStyleType != FILLSTYLE.RADIAL_GRADIENT
            || fills[1].fillStyleType != FILLSTYLE.SOLID || lines.length != 1) {
            throw new IllegalStateException("Unexpected El Toro fill and line styles");
        }
        Predicate<DepthState> keep = d -> d == state;
        var complete = raster(turret, frame, canvas, keep);
        write(complete, canvas, name, "tank", turret, frame.frame, null);
        var invisible = new RGBA(0, 0, 0, 0);
        var clearFill = new FILLSTYLE();
        clearFill.inShape3 = true;
        clearFill.color = invisible;
        var gradient = fills[0];
        var white = fills[1];
        var black = lines[0].color;
        try {
            fills[0] = clearFill;
            lines[0].color = invisible;
            swf.clearShapeCache();
            var fill = raster(turret, frame, canvas, keep);
            fills[1] = clearFill;
            lines[0].color = black;
            swf.clearShapeCache();
            var outline = raster(turret, frame, canvas, keep);
            fills[0] = gradient;
            lines[0].color = invisible;
            swf.clearShapeCache();
            var shading = raster(turret, frame, canvas, keep);
            assertSamePixels("El Toro decoration", complete, over(shading, fill, outline));
            write(fill, canvas, name + "_fill", "tank", turret, frame.frame, null);
            write(outline, canvas, name + "_outline", "tank", turret, frame.frame, null);
            write(shading, canvas, name + "_shading", "tank", turret, frame.frame, null);
        } finally {
            fills[0] = gradient;
            fills[1] = white;
            lines[0].color = black;
            swf.clearShapeCache();
        }
    }

    static void verifyLayers(Symbol symbol, Frame frame, RECT canvas, DepthState background,
                             BufferedImage under, BufferedImage base, BufferedImage overlay) {
        // Compare actual FFDec color transforms to independently composed exports.
        int maxDifference = 0;
        for (int rgb : new int[]{0xff0000, 0x00ff00, 0x0000ff, 0x262626, 0x666666}) {
            var tint = new CXFORMWITHALPHA(new ColorTransform());
            tint.hasAddTerms = tint.hasMultTerms = true;
            tint.redMultTerm = tint.greenMultTerm = tint.blueMultTerm = 0;
            tint.alphaMultTerm = 256;
            tint.redAddTerm = rgb >> 16;
            tint.greenAddTerm = rgb >> 8 & 255;
            tint.blueAddTerm = rgb & 255;
            var previous = background.colorTransForm;
            BufferedImage direct;
            try {
                background.colorTransForm = tint;
                direct = raster(symbol, frame, canvas, d -> true);
            } finally {
                background.colorTransForm = previous;
            }
            var painted = new BufferedImage(base.getWidth(), base.getHeight(), BufferedImage.TYPE_INT_ARGB_PRE);
            var paintedData = ((java.awt.image.DataBufferInt) painted.getRaster().getDataBuffer()).getData();
            for (int y = 0; y < base.getHeight(); y++) {
                for (int x = 0; x < base.getWidth(); x++) {
                    int a = base.getRGB(x, y) >>> 24;
                    int r = ((rgb >> 16) * a + 127) / 255;
                    int g = ((rgb >> 8 & 255) * a + 127) / 255;
                    int b = ((rgb & 255) * a + 127) / 255;
                    paintedData[y * base.getWidth() + x] = a << 24 | r << 16 | g << 8 | b;
                }
            }
            var assembled = new BufferedImage(base.getWidth(), base.getHeight(), BufferedImage.TYPE_INT_ARGB_PRE);
            var graphics = assembled.createGraphics();
            graphics.setComposite(AlphaComposite.SrcOver);
            if (under != null) graphics.drawImage(under, 0, 0, null);
            graphics.drawImage(painted, 0, 0, null);
            graphics.drawImage(overlay, 0, 0, null);
            graphics.dispose();
            var actual = (int[]) assembled.getRaster().getDataElements(0, 0, base.getWidth(), base.getHeight(), null);
            var expected = (int[]) direct.getRaster().getDataElements(0, 0, base.getWidth(), base.getHeight(), null);
            for (int i = 0; i < actual.length; i++) {
                for (int shift = 0; shift <= 24; shift += 8) {
                    int difference = Math.abs((actual[i] >>> shift & 255) - (expected[i] >>> shift & 255));
                    maxDifference = Math.max(maxDifference, difference);
                }
            }
        }
        if (maxDifference > 2) throw new IllegalStateException(String.format(
            "FFDec layer/color difference for symbol %d frame %d: %d",
            symbol.timeline.id, frame.frame + 1, maxDifference));
    }

    public static void main(String[] args) throws Exception {
        output = Path.of(args[0]);
        step = Integer.parseInt(args[1]);
        try (var writer = new java.io.PrintWriter(Files.newBufferedWriter(output.resolve("sprites.tsv")));
             var placementWriter = new java.io.PrintWriter(Files.newBufferedWriter(output.resolve("placements.tsv")))) {
            metadata = writer;
            placements = placementWriter;
            export();
            if (writer.checkError() || placementWriter.checkError()) {
                throw new java.io.IOException("Cannot write sprite metadata");
            }
        }
    }

    static void export() throws Exception {
        var swfs = new HashMap<String, SWF>();
        for (var line : Files.readAllLines(output.resolve("sources.tsv"))) {
            var cols = line.split("\t");
            try (var input = Files.newInputStream(Path.of(cols[1]))) {
                swfs.put(cols[0], new SWF(input, false));
            }
        }
        for (var line : Files.readAllLines(output.resolve("jobs.tsv"))) {
            var cols = line.split("\t");
            String file = cols[0], mode = cols[3], name = cols[4];
            var symbol = symbol(swfs.get(file), cols[1]);
            var canvas = canvas(symbol);
            if (mode.startsWith("laika")) {
                int pose = Integer.parseInt(cols[2]) - 1;
                write(laika(symbol, canvas, pose, mode.equals("laikaBlink"), d -> true),
                    canvas, name, file, symbol, 0, null);
                continue;
            }
            var frame = frame(symbol.timeline, cols[2]);
            if (mode.equals("horns")) {
                horns(swfs.get(file), symbol, frame, canvas, name);
                continue;
            }
            if (mode.equals("plain") || mode.equals("crate") || mode.equals("art")) {
                Predicate<DepthState> keep = switch (mode) {
                    case "crate" -> d -> d.depth == 1;
                    case "art" -> d -> d.depth > 1;
                    default -> d -> true;
                };
                write(raster(symbol, frame, canvas, keep),
                    canvas, name, file, symbol, frame.frame, null);
                continue;
            }
            if (!mode.equals("layers") && !mode.equals("mineOff")) {
                throw new IllegalArgumentException("Unexpected export mode " + mode);
            }
            var background = named(frame, "background");
            var base = raster(symbol, frame, canvas, d -> d.depth == background.depth);
            BufferedImage underlay = null;
            if (frame.layers.values().stream().anyMatch(d -> d.depth < background.depth && d.characterId > 0)) {
                underlay = raster(symbol, frame, canvas, d -> d.depth < background.depth);
                write(underlay, canvas, name + "_underlay", file, symbol, frame.frame, null);
            }
            var aboveBackground = (Predicate<DepthState>) d -> d.depth > background.depth;
            BufferedImage overlay;
            if (mode.equals("mineOff")) {
                var blinker = (Timelined) named(frame, "blinker").getCharacter();
                var first = blinker.getTimeline().getFrame(0);
                var original = first.layers;
                first.layers = blinker.getTimeline().getFrame(10).layers;
                try {
                    overlay = raster(symbol, frame, canvas, aboveBackground);
                    verifyLayers(symbol, frame, canvas, background, underlay, base, overlay);
                } finally {
                    first.layers = original;
                }
            } else {
                overlay = raster(symbol, frame, canvas, aboveBackground);
                verifyLayers(symbol, frame, canvas, background, underlay, base, overlay);
            }
            write(base, canvas, name + "_base", file, symbol, frame.frame, background);
            write(overlay, canvas, name + "_overlay", file, symbol, frame.frame, null);
        }
        laikaExports(swfs.get("laika"));
    }
}
`;

const swfPrefix = existsSync(join(source, 'TankTroublev40.swf')) ? '' : 'swf/';
const sources = {
  tank: `${swfPrefix}Assets/GameTank.swf`,
  crate: `${swfPrefix}Assets/Crate.swf`,
  main: `${swfPrefix}TankTroublev40.swf`,
  laika: `${swfPrefix}Assets/Laika.swf`,
};

function writeChanged(path, contents) {
  if (existsSync(path) && readFileSync(path).equals(contents)) return;
  const staging = `${path}.${process.pid}.tmp`;
  writeFileSync(staging, contents, { flag: 'wx' });
  try {
    renameSync(staging, path);
  } finally {
    rmSync(staging, { force: true });
  }
}

function regularPath(path, directory) {
  if (path === dirname(path)) return;
  regularPath(dirname(path), true);
  const stat = lstatSync(path, { throwIfNoEntry: false });
  if (stat && (directory ? !stat.isDirectory() : !stat.isFile())) {
    throw new Error(`Unexpected destination path type: ${path}`);
  }
}

const scratchParent = realpathSync(tmpdir());
const scratch = mkdtempSync(join(scratchParent, 'tank-skin-export-'));
try {
  if (!existsSync(library)) throw new Error(`FFDec jar not found: ${library}. Set FFDEC_JAR or pass the jar path.`);
  const inputs = Object.fromEntries(Object.entries(sources).map(([key, path]) => {
    const swf = join(source, path);
    return [key, { path, swf, sha256: createHash('sha256').update(readFileSync(swf)).digest('hex') }];
  }));
  writeFileSync(join(scratch, 'sources.tsv'), Object.entries(inputs)
    .map(([key, { swf }]) => `${key}\t${swf}`).join('\n'));
  writeFileSync(join(scratch, 'jobs.tsv'), jobs.map(job => job.join('\t')).join('\n'));
  const java = join(scratch, 'ExportSkinPack.java');
  writeFileSync(java, javaSource);
  const result = spawnSync('java', [
    '-Djava.awt.headless=true', `-Duser.home=${scratch}`, `-Djava.io.tmpdir=${scratch}`,
    '-cp', [library, join(dirname(library), 'lib', '*')].join(delimiter),
    java, scratch, String(20 / pixelsPerUnit),
  ], { stdio: 'inherit', cwd: scratch, env: { ...process.env, APPDATA: scratch, XDG_CONFIG_HOME: scratch } });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`Java exited with ${result.status}`);

  const sprites = {};
  for (const line of readFileSync(join(scratch, 'sprites.tsv'), 'utf8').trim().split(/\r?\n/)) {
    const [path, ax, ay, width, height, file, symbol, frame, background, sx, sy, tx, ty] = line.split('\t');
    if (!file || !inputs[file] || !/^[-a-z0-9_/]+\.png$/.test(path) || Object.hasOwn(sprites, path)) {
      throw new Error(`Unexpected FFDec output: ${line}`);
    }
    const anchor = [+ax, +ay];
    sprites[path] = {
      anchor, offset: anchor.map(value => -value / pixelsPerUnit),
      size: [+width, +height], source: { swf: file, symbol: +symbol, frame: +frame },
    };
    if (+background) Object.assign(sprites[path].source, {
      background: +background, background_scale: [+sx, +sy], background_translation_twips: [+tx, +ty],
    });
    if (path.startsWith('projectiles/mine_armed')) {
      sprites[path].source.blinker_frame = path.startsWith('projectiles/mine_armed_off') ? 11 : 1;
    }
  }
  const laikaPlacements = Object.fromEntries(readFileSync(join(scratch, 'placements.tsv'), 'utf8')
    .trim().split(/\r?\n/).map(line => {
      const [name, ...values] = line.split('\t');
      return [name, values.map(Number)];
    }));
  const manifest = {
    version: 1, pixels_per_unit: pixelsPerUnit,
    sources: Object.fromEntries(Object.entries(inputs).map(([key, { path, sha256 }]) => [key, { path, sha256 }])),
    weapon_names: ['bullet', ...Object.values(crates)],
    crate_labels: crates,
    turret_frames: {
      ...Object.fromEntries(Object.entries(turrets).map(([frame, name]) => [name, +frame])),
      unlabeled_frame_40: 40, untinted_frame_43: 43,
    },
    mine_blink: { symbol: 233, frames_per_phase: 10 },
    laika_head_frames: { idle: 1, scoff: 2, growl: 3, blink: 1 },
    laika_placements: laikaPlacements,
    sprites,
  };
  for (const relative of [...Object.keys(sprites), 'manifest.json']) {
    regularPath(join(destination, relative), false);
  }
  for (const relative of Object.keys(sprites)) {
    const target = join(destination, relative);
    mkdirSync(dirname(target), { recursive: true });
    writeChanged(target, readFileSync(join(scratch, relative)));
  }
  writeChanged(join(destination, 'manifest.json'), Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`));
  console.log(`Exported ${Object.keys(sprites).length} sprites to ${destination}`);
} finally {
  if (dirname(realpathSync(scratch)) === scratchParent) rmSync(scratch, { recursive: true, force: true });
}
