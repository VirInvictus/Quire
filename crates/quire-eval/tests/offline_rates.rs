use quire_eval::{Outcome, evaluate_sheet, set_exchange_rates};

// Run in a separate test binary because numbat fixes its rate cache for
// each process, and other test suites deliberately seed it.
#[test]
fn first_offline_currency_read_leaves_late_seeding_safe() {
    const VALID_SNAPSHOT: &str = r#"
<gesmes:Envelope xmlns:gesmes="http://www.gesmes.org/xml/2002-08-01">
  <Cube><Cube time="2026-12-29"><Cube currency="USD" rate="1.25"/></Cube></Cube>
</gesmes:Envelope>
"#;
    let check_offline = || {
        let sheet = evaluate_sheet("50 USD -> EUR");
        assert!(matches!(
            &sheet[0].outcome,
            Some(Outcome::Failed(error))
                if error.kind.to_string().contains("Could not load exchange rates")
        ));
    };
    check_offline();
    set_exchange_rates(VALID_SNAPSHOT);
    check_offline();
}
