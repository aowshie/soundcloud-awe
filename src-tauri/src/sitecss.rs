const SCROLLBAR: &str = r#"
*, html { scrollbar-width: auto !important; scrollbar-color: auto !important; }
::-webkit-scrollbar { width: 10px; height: 10px; background: transparent; }
::-webkit-scrollbar-track, ::-webkit-scrollbar-corner { background: transparent; }
::-webkit-scrollbar-thumb {
  background-color: rgba(255, 255, 255, 0.14);
  border: 3px solid transparent;
  border-radius: 10px;
  background-clip: padding-box;
  min-height: 40px;
}
::-webkit-scrollbar-thumb:hover { background-color: rgba(255, 255, 255, 0.3); }
::-webkit-scrollbar-thumb:active { background-color: rgba(255, 255, 255, 0.42); }
::-webkit-scrollbar-button { display: none; }
:root:has(> body.theme-light)::-webkit-scrollbar-thumb,
:root:has(> body.theme-light) ::-webkit-scrollbar-thumb,
:root.mui-theme-light::-webkit-scrollbar-thumb,
:root.mui-theme-light ::-webkit-scrollbar-thumb { background-color: rgba(0, 0, 0, 0.18); }
:root:has(> body.theme-light)::-webkit-scrollbar-thumb:hover,
:root:has(> body.theme-light) ::-webkit-scrollbar-thumb:hover,
:root.mui-theme-light::-webkit-scrollbar-thumb:hover,
:root.mui-theme-light ::-webkit-scrollbar-thumb:hover { background-color: rgba(0, 0, 0, 0.32); }
:root:has(> body.theme-light)::-webkit-scrollbar-thumb:active,
:root:has(> body.theme-light) ::-webkit-scrollbar-thumb:active,
:root.mui-theme-light::-webkit-scrollbar-thumb:active,
:root.mui-theme-light ::-webkit-scrollbar-thumb:active { background-color: rgba(0, 0, 0, 0.44); }
"#;

pub fn css() -> String {
    SCROLLBAR.to_string()
}
