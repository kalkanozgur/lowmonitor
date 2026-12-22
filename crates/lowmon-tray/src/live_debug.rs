use super::*;
#[test]
#[ignore]
fn live() {
    let mut f = connect().unwrap();
    eprintln!("bağlandı");
    proto::write(
        &mut f,
        &ClientMsg::Hello {
            proto: PROTO,
            role: Role::Tray,
        },
    )
    .unwrap();
    eprintln!("hello yazıldı");
    proto::write(
        &mut f,
        &ClientMsg::Subscribe {
            channels: CH_SAMPLE | CH_EVENT,
            rate_ms: RATE_MS,
        },
    )
    .unwrap();
    eprintln!("subscribe yazıldı");
    for _ in 0..4 {
        eprintln!(
            "{:?}",
            proto::read::<ServerMsg>(&mut f)
                .map(|m| format!("{m:?}").chars().take(80).collect::<String>())
        );
    }
}
