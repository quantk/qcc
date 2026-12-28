//! The models offered. Each file is pinned to a revision, its size and checksum.

pub struct File {
    pub name: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    /// Languages, author and license: the app shows it beside the name.
    pub description: &'static str,
    pub speech: File,
}

impl Model {
    /// The model itself goes first: its progress is the one shown.
    pub fn files(&self) -> [&File; 2] {
        [&self.speech, &VAD]
    }
}

/// Tells speech from silence for every model (Silero VAD, MIT).
pub const VAD: File = File {
    name: "silero-vad-v6.2-F32.gguf",
    url: "https://huggingface.co/handy-computer/silero-vad-v6.2-gguf/resolve/a9b2d61c20ae4ddf3644edb34969e8185a485448/silero-vad-v6.2-F32.gguf",
    size: 1_241_056,
    sha256: "0d871a800c420fdd5d1b17a3aea4296d1c39608f0ff4a9295eb76457eb1c88e6",
};

pub const MODELS: [Model; 2] = [
    Model {
        id: "gigaam-v4",
        name: "GigaAM v4",
        description: "Russian and English · Sber, MIT",
        speech: File {
            name: "gigaam-v4-e2e-rnnt-Q8_0.gguf",
            url: "https://huggingface.co/handy-computer/gigaam-v4-e2e-rnnt-gguf/resolve/442d9ac7b0e71f6db48ad8021600a51bf48509c8/gigaam-v4-e2e-rnnt-Q8_0.gguf",
            size: 255_076_352,
            sha256: "debd6179b9948beba5c60c0944285e577f732610dd50dee1233884e4b46e3e29",
        },
    },
    Model {
        id: "parakeet-v3",
        name: "Parakeet v3",
        description: "25 European languages · NVIDIA, CC BY 4.0",
        speech: File {
            name: "parakeet-tdt-0.6b-v3-Q8_0.gguf",
            url: "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf/resolve/d8d8c32cb2017c57e5307767343e97870f8a7f53/parakeet-tdt-0.6b-v3-Q8_0.gguf",
            size: 739_508_576,
            sha256: "5859f77944efcd8eafa23a6350731960b2b55b2203df51f319665c807d802cc7",
        },
    },
];

pub fn model(id: &str) -> Result<&'static Model, String> {
    MODELS.iter().find(|model| model.id == id).ok_or_else(|| format!("there is no model {id:?}"))
}
