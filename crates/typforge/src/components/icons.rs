pub enum IconFile {
    Typst,
    Pdf,
    Image,
    Bilio,
    Csv,
    Xlsx,
}

impl IconFile {
    pub fn path(&self) -> &'static str {
        match self {
            Self::Typst => "icons_file/typst.svg",
            Self::Pdf => "icons_file/pdf.svg",
            Self::Image => "icons_file/image.svg",
            Self::Bilio => "icons_file/bilio.svg",
            Self::Csv => "icons_file/csv.svg",
            Self::Xlsx => "icons_file/xlsx.svg",
        }
    }
}
