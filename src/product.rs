//! The product name of a reMarkable, from what the server knows: the board the tablet link read on it, or else the
//! prefix of the serial the tablet pairs with. Without either it is "reMarkable".

/// The product a board stands for (`/proc/device-tree/model`, as "reMarkable Chiappa").
fn from_board(board: &str) -> Option<&'static str> {
    let b = board.to_ascii_lowercase();
    Some(if b.contains("chiappa") {
        "reMarkable Paper Pro Move"
    } else if b.contains("ferrari") {
        "reMarkable Paper Pro"
    } else if b.contains("remarkable 2") {
        "reMarkable 2"
    } else if b.contains("remarkable 1") || b.contains("prototype 1") || b.contains("zero-gravitas") {
        "reMarkable 1"
    } else {
        return None;
    })
}

/// The product a serial's prefix stands for: a hint, as the board is sure.
fn from_serial(id: &str) -> Option<&'static str> {
    const PREFIXES: &[(&str, &str)] = &[("RM100-", "reMarkable 1"), ("RM110-", "reMarkable 2"), ("RM03", "reMarkable Paper Pro Move")];
    PREFIXES.iter().find(|(p, _)| id.starts_with(p)).map(|(_, name)| *name)
}

/// The name to show for a device that calls itself `desc`: a tablet's product, or an app's own description.
pub fn name(desc: &str, device_id: &str, board: &str) -> String {
    if !desc.eq_ignore_ascii_case("remarkable") {
        return desc.to_string();
    }
    from_board(board).or_else(|| from_serial(device_id)).unwrap_or("reMarkable").to_string()
}

#[cfg(test)]
mod tests {
    use super::name;

    #[test]
    fn a_tablet_is_named_by_its_board_then_its_serial() {
        assert_eq!(name("remarkable", "CHANGE_ME", "reMarkable Chiappa"), "reMarkable Paper Pro Move");
        assert_eq!(name("remarkable", "CHANGE_ME", "reMarkable Ferrari"), "reMarkable Paper Pro");
        assert_eq!(name("remarkable", "CHANGE_ME", "reMarkable 2.0"), "reMarkable 2");
        assert_eq!(name("remarkable", "RM110-000-00000", ""), "reMarkable 2");
        assert_eq!(name("remarkable", "RM100-000-00000", ""), "reMarkable 1");
        assert_eq!(name("remarkable", "RM03A0000000000", ""), "reMarkable Paper Pro Move");
        // the board wins over the serial
        assert_eq!(name("remarkable", "RM110-000-00000", "reMarkable Chiappa"), "reMarkable Paper Pro Move");
        assert_eq!(name("remarkable", "CHANGE_ME", ""), "reMarkable");
        // an app keeps its own description
        assert_eq!(name("desktop-windows", "CHANGE_ME", ""), "desktop-windows");
    }
}
