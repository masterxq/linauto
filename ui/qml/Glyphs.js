// SPDX-License-Identifier: GPL-3.0-or-later
// Outlines of the maneuver arrows on a field of 100 x 100, as SVG paths:
//   main   the way to take, a line
//   faint  the other ways of the junction, a line
//   head   the point of the arrow, a filled area
//   disc   other filled areas
//   number where the number of the exit goes (center)
.pragma library

// No news from the network: waves and a small cross, slim lines.
const unheard = { line: "M8 42C30 18 70 18 92 42M26 62C34 54 42 50 50 50M62 62L90 90M90 62L62 90" };

const HeadLength = 27, HeadHalf = 20;

function p(x, y) {
    return x.toFixed(1) + " " + y.toFixed(1);
}
// Direction in degrees, 0 up, clockwise.
function toward(angle) {
    const a = angle * Math.PI / 180;
    return [Math.sin(a), -Math.cos(a)];
}
function head(x, y, angle, size = 1) {
    const [dx, dy] = toward(angle);
    const l = HeadLength * size, h = HeadHalf * size;
    return "M" + p(x + dx * l, y + dy * l) + " L" + p(x - dy * h, y + dx * h) + " L" + p(x + dy * h, y - dx * h) + " Z";
}
// Comes in from below at x and turns by the angle at the height pivot.
function bend(angle, x, pivot, length) {
    const [dx, dy] = toward(angle);
    const r = Math.min(14, length * 0.7);
    return {
        main: "M" + p(x, 95) + " L" + p(x, pivot + r) + " Q" + p(x, pivot) + " " + p(x + dx * r, pivot + dy * r)
            + " L" + p(x + dx * length, pivot + dy * length),
        head: head(x + dx * length, pivot + dy * length, angle)
    };
}
const straight = { main: "M50 95 L50 32", head: head(50, 32, 0) };

const turns = {
    straight: () => straight,
    continue: () => straight,
    depart: () => straight,
    slight_right: () => bend(40, 34, 60, 30),
    turn_right: () => bend(90, 28, 42, 40),
    sharp_right: () => bend(135, 32, 28, 34),
    uturn: () => ({ main: "M72 95 L72 40 C72 14 30 14 30 40 L30 62", head: head(30, 62, 180) }),
    fork_right: () => ({ main: "M50 95 L50 74 C50 54 74 60 74 40 L74 34", head: head(74, 34, 0),
                         faint: "M50 74 C50 54 24 60 24 40 L24 12" }),
    keep_right: () => ({ main: "M40 95 L40 74 C40 54 68 60 68 40 L68 34", head: head(68, 34, 0),
                         faint: "M26 95 L26 12" }),
    ramp_right: () => ({ main: "M32 95 L32 78 C32 62 44 58 56 45", head: head(56, 45, 45),
                         faint: "M32 78 L32 10" }),
    merge: () => ({ main: "M26 95 C26 66 54 74 54 48 L54 32", head: head(54, 32, 0),
                    faint: "M80 95 C80 66 54 74 54 48" }),
    arrive: () => ({ disc: "M50 94 C50 94 20 62 20 38 A30 30 0 1 1 80 38 C80 62 50 94 50 94 Z M50 50 A12 12 0 1 0 50 26 A12 12 0 1 0 50 50 Z" }),
    exit_roundabout: () => ({ main: "M46 60 C54 60 58 54 64 46", head: head(64, 46, 40),
                              faint: "M31 40 A21 21 0 1 0 52 68" })
};

// Entry from below, against the clock to the exit. Without its angle: the ring only.
function roundabout(exitAngle) {
    // The way back lies beside the way in.
    const known = exitAngle !== undefined;
    const angle = !known ? 0 : exitAngle > 160 || exitAngle < -150 ? -150 : exitAngle;
    const [dx, dy] = toward(angle);
    // Moved to where the exit leaves room.
    const r = 19, cx = known ? 50 - dx * 14 : 50, cy = known ? 54 - dy * 3 : 50;
    const ring = "M" + p(cx, cy + r) + " A19 19 0 1 0 " + p(cx, cy - r) + " A19 19 0 1 0 " + p(cx, cy + r) + " Z";
    const stem = "M" + p(cx, 97) + " L" + p(cx, cy + r);
    if (!known)
        return { main: stem + " " + ring, number: [cx, cy] };
    return {
        faint: ring,
        main: stem + " A19 19 0 " + (angle < 0 ? 1 : 0) + " 0 " + p(cx + dx * r, cy + dy * r)
            + " L" + p(cx + dx * (r + 10), cy + dy * (r + 10)),
        head: head(cx + dx * (r + 10), cy + dy * (r + 10), angle, 0.8),
        number: [cx, cy]
    };
}

// {main, faint, head, disc, number, mirrored} for a maneuver type of the core.
function maneuver(type, exitAngle) {
    if (type === "roundabout")
        return roundabout(exitAngle);
    if (turns[type])
        return turns[type]();
    const other = turns[type.replace(/left$/, "right")];
    return other ? Object.assign({ mirrored: true }, other()) : straight;
}

const laneAngles = { "sharp left": -135, "left": -90, "slight left": -40, "straight": 0, "none": 0,
                     "slight right": 40, "right": 90, "sharp right": 135 };

// All arrows of a lane from the same stem.
function lane(arrows) {
    const names = arrows && arrows.length > 0 ? arrows : ["none"];
    const shapes = names.map(name => {
        if (name === "uturn")
            return { main: "M64 95 L64 40 C64 18 30 18 30 40 L30 58", head: head(30, 58, 180) };
        const angle = laneAngles[name] || 0;
        if (angle === 0)
            return straight;
        const x = names.length > 1 ? 50 : 50 - Math.sign(angle) * 16;
        return bend(angle, x, Math.abs(angle) > 90 ? 34 : Math.abs(angle) < 90 ? 60 : 50, 22);
    });
    return { main: shapes.map(s => s.main).join(" "), head: shapes.map(s => s.head).join(" ") };
}
