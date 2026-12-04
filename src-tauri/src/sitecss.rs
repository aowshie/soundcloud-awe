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
"#;

pub fn css() -> String {
    SCROLLBAR.to_string()
}
