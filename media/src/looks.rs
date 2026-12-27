//! The six looks, as they are in Toast ("Your media: wet paint" and so on): their
//! names, their shaders and the four sliders each one has of its own.

/// One slider of a look. 1.0 is how the look is in Toast.
pub struct Knob {
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub start: f32,
}

pub struct Look {
    /// Its name in the settings file and on the command line.
    pub key: &'static str,
    pub label: &'static str,
    pub about: &'static str,
    pub shader: &'static str,
    /// A look that builds on its own last frame has a second shader for that.
    pub sim: Option<&'static str>,
    pub knobs: [Knob; 4],
}

const fn knob(name: &'static str, min: f32, max: f32) -> Knob {
    Knob { name, min, max, start: 1.0 }
}

pub static LOOKS: [Look; 6] = [
    Look {
        key: "plain",
        label: "As it is",
        about: "Your picture or video itself, drifting slowly.",
        shader: include_str!("../assets/looks/plain.glsl"),
        sim: None,
        knobs: [
            knob("Drift", 0.0, 3.0),
            knob("Brightness", 0.2, 1.5),
            knob("Colour", 0.0, 2.0),
            Knob { name: "Zoom on the beat", min: 0.0, max: 4.0, start: 0.0 },
        ],
    },
    Look {
        key: "wet",
        label: "Wet paint",
        about: "The picture runs like thick wet paint, and settles when things are quiet.",
        shader: include_str!("../assets/looks/wet.glsl"),
        sim: Some(include_str!("../assets/looks/wetSim.glsl")),
        knobs: [
            knob("Flow", 0.0, 3.0),
            knob("Hold the picture", 0.05, 4.0),
            knob("Paint thickness", 0.0, 3.0),
            knob("Colour shimmer", 0.0, 3.0),
        ],
    },
    Look {
        key: "oil",
        label: "Oil paint",
        about: "Flat dabs of colour with brush hairs on canvas.",
        shader: include_str!("../assets/looks/oil.glsl"),
        sim: None,
        knobs: [knob("Brush size", 0.3, 3.0), knob("Brush marks", 0.0, 3.0), knob("Canvas", 0.0, 4.0), knob("Colour", 0.0, 1.8)],
    },
    Look {
        key: "ridge",
        label: "Ridge lines",
        about: "Rows of glowing lines that rise where the picture is bright.",
        shader: include_str!("../assets/looks/ridge.glsl"),
        sim: None,
        knobs: [
            knob("Number of lines", 0.3, 2.5),
            knob("Height", 0.0, 3.0),
            knob("Line thickness", 0.5, 4.0),
            knob("Picture's colour", 0.0, 1.33),
        ],
    },
    Look {
        key: "pins",
        label: "Pin screen",
        about: "A board of square pins pushed out by the picture's light.",
        shader: include_str!("../assets/looks/pins.glsl"),
        sim: None,
        knobs: [knob("Pin size", 0.4, 3.0), knob("Height", 0.1, 2.5), knob("Camera sway", 0.0, 2.5), knob("Edge light", 0.0, 4.0)],
    },
    Look {
        key: "shards",
        label: "Shards",
        about: "Broken panes of glass that split smaller as things get lively.",
        shader: include_str!("../assets/looks/shards.glsl"),
        sim: None,
        knobs: [knob("Shard size", 0.4, 3.0), knob("Movement", 0.0, 5.0), knob("Tilt", 0.0, 3.0), knob("Edge light", 0.0, 4.0)],
    },
];

/// The look with this key.
pub fn find(key: &str) -> Option<&'static Look> {
    LOOKS.iter().find(|l| l.key == key)
}

impl Look {
    /// The look's whole shader: the shared start, its own part, the shared end.
    pub fn source(&self) -> String {
        [include_str!("../assets/looks/head.glsl"), self.shader, include_str!("../assets/looks/foot.glsl")].concat()
    }

    /// Its simulation's whole shader.
    pub fn sim_source(&self) -> Option<String> {
        Some([include_str!("../assets/looks/head.glsl"), self.sim?, include_str!("../assets/looks/footSim.glsl")].concat())
    }

    pub fn start_knobs(&self) -> [f32; 4] {
        [0, 1, 2, 3].map(|i| self.knobs[i].start)
    }
}
