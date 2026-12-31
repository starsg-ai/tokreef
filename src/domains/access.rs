/// All employees require a globally enabled model and an explicit personal grant.
pub fn allows(enabled: bool, listed: bool) -> bool {
    enabled && listed
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_permissions_are_required() {
        for (enabled, listed, expected) in [
            (false, false, false),
            (false, true, false),
            (true, false, false),
            (true, true, true),
        ] {
            assert_eq!(super::allows(enabled, listed), expected)
        }
    }
}
