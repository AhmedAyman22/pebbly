//! Dev tool: signs in to Gmail with an app password, keeps the login as the settings window does,
//! and prints what the mail worker says.
//! Usage: `mailprobe <seconds> <address> <app password> [--primary]`.

use pebbly::activities::mail::app_password;
use pebbly::activities::mail_worker::{check, save_login, MailMailbox, MailWorker, Watch};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [seconds, address, password, ..] = args.as_slice() else { return println!("mailprobe <seconds> <address> <app password> [--primary]") };
    let Some(password) = app_password(password) else { return println!("not an app password") };
    if let Err(e) = check(address, &password) {
        return println!("sign-in: {e:?}");
    }
    save_login(address, &password).expect("keep the login");
    let mailbox = MailMailbox::default();
    let theirs = mailbox.clone();
    let watch = Watch { on: true, address: address.clone(), primary: args.iter().any(|a| a == "--primary") };
    let _worker = MailWorker::start(watch, mailbox, move || {
        let Ok(mut m) = theirs.lock() else { return };
        println!("{:?} {:?}", m.link, m.inbox);
        for mail in m.new.drain(..) {
            println!("{mail:#?}");
        }
    });
    std::thread::sleep(std::time::Duration::from_secs(seconds.parse().unwrap_or(60)));
}
