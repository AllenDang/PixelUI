fn main() {
    #[cfg(any(
        feature = "atspi-transport",
        feature = "gallery-gio-probe",
        feature = "gallery-gio-chooser-probe"
    ))]
    {
        let gio = pkg_config::probe_library("gio-2.0")
            .expect("install GIO development headers for the transport experiment");
        let mut compiler = cc::Build::new();
        for include in gio.include_paths {
            compiler.include(include);
        }
        #[cfg(feature = "atspi-transport")]
        {
            println!("cargo:rerun-if-changed=src/atspi_transport.c");
            compiler.file("src/atspi_transport.c");
        }
        #[cfg(feature = "gallery-gio-probe")]
        {
            println!("cargo:rerun-if-changed=src/atspi_gallery.c");
            compiler.file("src/atspi_gallery.c");
        }
        #[cfg(feature = "gallery-gio-chooser-probe")]
        {
            println!("cargo:rerun-if-changed=src/portal_chooser.c");
            compiler.file("src/portal_chooser.c");
        }
        compiler
            .warnings_into_errors(true)
            .compile("pixelui_gio_probe");
    }
}
