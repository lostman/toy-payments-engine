use toy_payments_engine::amount::Amount;

#[test]
fn parses_decimal_forms_exactly() {
    for (input, units) in [
        ("0", 0),
        ("0.0000", 0),
        ("3", 30_000),
        ("12.5", 125_000),
        ("1.2300", 12_300),
        (".75", 7_500),
        ("10.", 100_000),
        ("+2.5", 25_000),
        ("-0.0001", -1),
        ("1.50000", 15_000),
    ] {
        assert_eq!(input.parse::<Amount>(), Ok(Amount(units)), "{input:?}");
    }
}

#[test]
fn rejects_malformed_amounts_and_excess_precision() {
    for input in [
        "", ".", "+", "-", "-.", "+.", "1.2.3", "1e2", "NaN", "1,5", "--1", "+-1", " 1", "1 ",
        "0.00001", "1.00001",
    ] {
        assert!(input.parse::<Amount>().is_err(), "accepted {input:?}");
    }
}

#[test]
fn accepts_integer_bounds_and_rejects_overflow() {
    assert_eq!("922337203685477.5807".parse(), Ok(Amount(i64::MAX)));
    assert_eq!("-922337203685477.5808".parse(), Ok(Amount(i64::MIN)));

    for input in ["922337203685477.5808", "-922337203685477.5809"] {
        assert_eq!(input.parse::<Amount>(), Err("amount out of range"));
    }
}

#[test]
fn formats_four_decimal_places_and_round_trips() {
    for (units, expected) in [
        (0, "0.0000"),
        (1, "0.0001"),
        (-1, "-0.0001"),
        (10_000, "1.0000"),
        (123_456, "12.3456"),
        (i64::MAX, "922337203685477.5807"),
        (i64::MIN, "-922337203685477.5808"),
    ] {
        let value = Amount(units);
        assert_eq!(value.to_string(), expected);
        assert_eq!(value.to_string().parse::<Amount>(), Ok(value));
    }
}
