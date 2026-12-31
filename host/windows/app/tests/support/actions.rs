//! The buttons that an element offers to a client, in the property that browsers use for them.
use super::*;
use windows_core::{w, GUID};

#[test]
#[ignore = "requires a signed-in Windows 11 session for UI Automation"]
fn a_client_presses_the_buttons_that_an_element_names() -> Result<()> {
    const PAGE: &str = r#"component App:
  state plays = 0
  action play:
    plays = plays + 1
  view:
    column align-items="start":
      text "Example sentence" aria-actions="listen stop"
      button (plays == 0 ? "Listen" : "Listen again") id="listen" press=play
      button "Stop" id="stop" press=play disabled=(plays > 0)
      text `Played ${plays}`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        let registrar: IUIAutomationRegistrar =
            CoCreateInstance(&CUIAutomationRegistrar, None, CLSCTX_INPROC_SERVER)?;
        let property = registrar.RegisterProperty(&UIAutomationPropertyInfo {
            guid: GUID::from_u128(0x8c787ac3_0405_4c94_ac09_7a56a173f7ef),
            pProgrammaticName: w!("AccessibleActions"),
            r#type: UIAutomationType_ElementArray,
        })?;
        let offered = |name: &str| -> Result<Vec<IUIAutomationElement>> {
            let element = until(name, || window.find(name));
            let value = element.GetCurrentPropertyValue(UIA_PROPERTY_ID(property))?;
            let Ok(all) = windows_core::IUnknown::try_from(&value) else {
                return Ok(Vec::new());
            };
            let all: IUIAutomationElementArray = all.cast()?;
            (0..all.Length()?).map(|i| all.GetElement(i)).collect()
        };
        let names = |name: &str| {
            let all = offered(name).unwrap().into_iter();
            all.map(|e| e.CurrentName().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(names("Example sentence"), ["Listen", "Stop"]);
        assert_eq!(names("Played 0"), [""; 0]);
        let listen: IUIAutomationInvokePattern =
            offered("Example sentence")?[0].GetCurrentPatternAs(UIA_InvokePatternId)?;
        listen.Invoke()?;
        window.shows("Played 1");
        assert_eq!(names("Example sentence"), ["Listen again"]);
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}
