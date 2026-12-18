//! Well-known websites and their official addresses, so the address bar can offer the real site before it is in
//! the history, and without the internet. Roughly most visited first: that order breaks ties.
//!
//! Every address here must be the owner's own. When unsure, leave a site out: a wrong one sends people to a fake.

use crate::suggest::{Suggestion, short};

/// Name, official address, and other names people type for it.
type Site = (&'static str, &'static str, &'static [&'static str]);

#[rustfmt::skip]
pub const SITES: &[Site] = &[
    // Search, mail and the big platforms
    ("Google", "https://www.google.com/", &[]),
    ("YouTube", "https://www.youtube.com/", &["yt"]),
    ("Gmail", "https://mail.google.com/", &["google mail", "email"]),
    ("Facebook", "https://www.facebook.com/", &["fb"]),
    ("Instagram", "https://www.instagram.com/", &["insta", "ig"]),
    ("WhatsApp Web", "https://web.whatsapp.com/", &["whatsapp", "wa", "whats app"]),
    ("X", "https://x.com/", &["twitter"]),
    ("TikTok", "https://www.tiktok.com/", &["tik tok"]),
    ("Wikipedia", "https://www.wikipedia.org/", &["wiki"]),
    ("Reddit", "https://www.reddit.com/", &[]),
    ("LinkedIn", "https://www.linkedin.com/", &["linked in"]),
    ("Pinterest", "https://www.pinterest.com/", &[]),
    ("Snapchat", "https://www.snapchat.com/", &["snap"]),
    ("Telegram Web", "https://web.telegram.org/", &["telegram"]),
    ("Discord", "https://discord.com/app", &[]),
    ("Messenger", "https://www.messenger.com/", &["facebook messenger"]),
    ("Threads", "https://www.threads.com/", &[]),
    ("Quora", "https://www.quora.com/", &[]),
    ("Tumblr", "https://www.tumblr.com/", &[]),
    ("Twitch", "https://www.twitch.tv/", &[]),
    ("Bing", "https://www.bing.com/", &[]),
    ("DuckDuckGo", "https://duckduckgo.com/", &["ddg"]),
    ("Brave Search", "https://search.brave.com/", &[]),
    ("Yahoo", "https://www.yahoo.com/", &[]),
    ("Yahoo Mail", "https://mail.yahoo.com/", &[]),
    ("Outlook", "https://outlook.live.com/", &["hotmail", "outlook mail", "microsoft mail"]),
    ("Proton Mail", "https://mail.proton.me/", &["protonmail"]),
    // AI
    ("ChatGPT", "https://chatgpt.com/", &["openai", "chat gpt", "gpt"]),
    ("Claude", "https://claude.ai/", &["anthropic"]),
    ("Gemini", "https://gemini.google.com/", &["google gemini", "bard"]),
    ("Microsoft Copilot", "https://copilot.microsoft.com/", &["copilot"]),
    ("Perplexity", "https://www.perplexity.ai/", &[]),
    ("DeepSeek", "https://chat.deepseek.com/", &["deep seek"]),
    ("Grok", "https://grok.com/", &[]),
    ("Meta AI", "https://www.meta.ai/", &[]),
    ("NotebookLM", "https://notebooklm.google.com/", &["notebook lm"]),
    ("Google AI Studio", "https://aistudio.google.com/", &["ai studio"]),
    ("Hugging Face", "https://huggingface.co/", &["huggingface"]),
    ("Mistral Le Chat", "https://chat.mistral.ai/", &["mistral", "le chat"]),
    ("Poe", "https://poe.com/", &[]),
    ("Character.AI", "https://character.ai/", &["character ai"]),
    ("Midjourney", "https://www.midjourney.com/", &[]),
    ("Canva", "https://www.canva.com/", &[]),
    ("Grammarly", "https://www.grammarly.com/", &[]),
    ("QuillBot", "https://quillbot.com/", &["quill bot"]),
    // Google
    ("Google Drive", "https://drive.google.com/", &["drive", "gdrive"]),
    ("Google Docs", "https://docs.google.com/document/", &["docs"]),
    ("Google Sheets", "https://docs.google.com/spreadsheets/", &["sheets"]),
    ("Google Slides", "https://docs.google.com/presentation/", &["slides"]),
    ("Google Forms", "https://docs.google.com/forms/", &["forms"]),
    ("Google Calendar", "https://calendar.google.com/", &["calendar"]),
    ("Google Maps", "https://www.google.com/maps", &["maps"]),
    ("Google Translate", "https://translate.google.com/", &["translate"]),
    ("Google Photos", "https://photos.google.com/", &["photos"]),
    ("Google Meet", "https://meet.google.com/", &["meet"]),
    ("Google Classroom", "https://classroom.google.com/", &["classroom"]),
    ("Google Keep", "https://keep.google.com/", &["keep"]),
    ("Google News", "https://news.google.com/", &[]),
    ("Google Scholar", "https://scholar.google.com/", &["scholar"]),
    ("Google Play", "https://play.google.com/", &["play store"]),
    ("Google Account", "https://myaccount.google.com/", &["my account"]),
    ("Google Search Console", "https://search.google.com/search-console", &["search console"]),
    ("Google Analytics", "https://analytics.google.com/", &["analytics"]),
    ("Google Cloud", "https://console.cloud.google.com/", &["gcp", "cloud console"]),
    ("Firebase", "https://console.firebase.google.com/", &[]),
    ("Google Colab", "https://colab.research.google.com/", &["colab"]),
    ("Google Earth", "https://earth.google.com/", &[]),
    ("Google Fonts", "https://fonts.google.com/", &[]),
    ("Blogger", "https://www.blogger.com/", &[]),
    ("YouTube Music", "https://music.youtube.com/", &["yt music"]),
    ("YouTube Studio", "https://studio.youtube.com/", &["yt studio"]),
    // Microsoft and Apple
    ("Microsoft", "https://www.microsoft.com/", &[]),
    ("Microsoft 365", "https://www.office.com/", &["office", "office 365", "m365"]),
    ("OneDrive", "https://onedrive.live.com/", &["one drive"]),
    ("Microsoft Teams", "https://teams.microsoft.com/", &["teams"]),
    ("Microsoft Account", "https://account.microsoft.com/", &[]),
    ("Microsoft Learn", "https://learn.microsoft.com/", &["msdn", "microsoft docs"]),
    ("Xbox", "https://www.xbox.com/", &[]),
    ("Apple", "https://www.apple.com/", &[]),
    ("iCloud", "https://www.icloud.com/", &["i cloud"]),
    // Shopping
    ("Amazon", "https://www.amazon.com/", &[]),
    ("eBay", "https://www.ebay.com/", &[]),
    ("AliExpress", "https://www.aliexpress.com/", &["ali express"]),
    ("Alibaba", "https://www.alibaba.com/", &[]),
    ("Temu", "https://www.temu.com/", &[]),
    ("Shein", "https://www.shein.com/", &[]),
    ("Etsy", "https://www.etsy.com/", &[]),
    ("IKEA", "https://www.ikea.com/", &[]),
    // Pakistan: shopping and services
    ("Daraz", "https://www.daraz.pk/", &["daraz pk"]),
    ("OLX Pakistan", "https://www.olx.com.pk/", &["olx"]),
    ("PakWheels", "https://www.pakwheels.com/", &["pak wheels"]),
    ("Zameen", "https://www.zameen.com/", &["zameen com"]),
    ("Graana", "https://www.graana.com/", &[]),
    ("Rozee.pk", "https://www.rozee.pk/", &["rozee"]),
    ("Mustakbil", "https://www.mustakbil.com/", &[]),
    ("foodpanda Pakistan", "https://www.foodpanda.pk/", &["foodpanda", "food panda"]),
    ("Careem", "https://www.careem.com/", &[]),
    ("inDrive", "https://indrive.com/", &["indriver"]),
    ("Bykea", "https://www.bykea.com/", &[]),
    ("PriceOye", "https://priceoye.pk/", &["price oye"]),
    ("Khaadi", "https://pk.khaadi.com/", &[]),
    ("Gul Ahmed", "https://www.gulahmedshop.com/", &["ideas", "gulahmed"]),
    ("Sapphire", "https://pk.sapphireonline.pk/", &[]),
    ("J.", "https://www.junaidjamshed.com/", &["junaid jamshed", "j dot"]),
    ("Outfitters", "https://outfitters.com.pk/", &[]),
    ("Bata Pakistan", "https://www.bata.com.pk/", &["bata"]),
    ("Sana Safinaz", "https://www.sanasafinaz.com/", &[]),
    ("Limelight", "https://www.limelight.pk/", &[]),
    ("Bonanza Satrangi", "https://bonanzasatrangi.com/", &["bonanza"]),
    ("Alkaram Studio", "https://www.alkaramstudio.com/", &["alkaram"]),
    ("Chase Value", "https://chasevalue.pk/", &[]),
    ("Imtiaz", "https://imtiaz.com.pk/", &["imtiaz super market"]),
    ("Naheed", "https://www.naheed.pk/", &[]),
    ("Metro Online Pakistan", "https://www.metro-online.pk/", &["metro"]),
    ("Bookme", "https://bookme.pk/", &["book me"]),
    ("Sastaticket", "https://www.sastaticket.pk/", &["sasta ticket"]),
    ("Daewoo Express", "https://daewoo.com.pk/", &["daewoo"]),
    ("Faisal Movers", "https://faisalmovers.com/", &[]),
    ("Pakistan Railways", "https://www.pakrail.gov.pk/", &["pakrail", "railways"]),
    ("PIA", "https://www.piac.com.pk/", &["pakistan international airlines"]),
    ("Airblue", "https://www.airblue.com/", &["air blue"]),
    ("SereneAir", "https://www.sereneair.com/", &["serene air"]),
    ("AirSial", "https://www.airsial.com/", &["air sial"]),
    ("Fly Jinnah", "https://www.flyjinnah.com/", &["flyjinnah"]),
    // Pakistan: money
    ("JazzCash", "https://www.jazzcash.com.pk/", &["jazz cash"]),
    ("Easypaisa", "https://easypaisa.com.pk/", &["easy paisa"]),
    ("SadaPay", "https://sadapay.pk/", &["sada pay"]),
    ("NayaPay", "https://www.nayapay.com/", &["naya pay"]),
    ("HBL", "https://www.hbl.com/", &["habib bank"]),
    ("Meezan Bank", "https://www.meezanbank.com/", &["meezan"]),
    ("UBL", "https://www.ubldigital.com/", &["united bank"]),
    ("MCB Bank", "https://www.mcb.com.pk/", &["mcb"]),
    ("Allied Bank", "https://www.abl.com/", &["abl"]),
    ("Bank Alfalah", "https://www.bankalfalah.com/", &["alfalah"]),
    ("National Bank of Pakistan", "https://www.nbp.com.pk/", &["nbp"]),
    ("Standard Chartered Pakistan", "https://www.sc.com/pk/", &["standard chartered", "scb"]),
    ("Bank Al Habib", "https://www.bankalhabib.com/", &[]),
    ("Faysal Bank", "https://www.faysalbank.com/", &[]),
    ("Askari Bank", "https://www.askaribank.com/", &["askari"]),
    ("State Bank of Pakistan", "https://www.sbp.org.pk/", &["sbp"]),
    ("Pakistan Stock Exchange", "https://www.psx.com.pk/", &["psx"]),
    // Pakistan: government, education and bills
    ("NADRA", "https://www.nadra.gov.pk/", &[]),
    ("Pak-ID", "https://id.nadra.gov.pk/", &["pak id", "nadra online"]),
    ("FBR", "https://www.fbr.gov.pk/", &["federal board of revenue"]),
    ("FBR IRIS", "https://iris.fbr.gov.pk/", &["iris", "tax return"]),
    ("Passport Online", "https://onlinemrp.dgip.gov.pk/", &["passport", "dgip"]),
    ("Pakistan Citizen's Portal", "https://citizenportal.gov.pk/", &["citizen portal"]),
    ("PTA", "https://www.pta.gov.pk/", &[]),
    ("DIRBS", "https://dirbs.pta.gov.pk/", &["pta mobile registration"]),
    ("HEC", "https://www.hec.gov.pk/", &["higher education commission"]),
    ("Punjab Safe City", "https://psca.gop.pk/", &["e challan", "psca"]),
    ("Excise and Taxation Punjab", "https://excise.punjab.gov.pk/", &["excise punjab"]),
    ("Punjab Portal", "https://punjab.gov.pk/", &[]),
    ("Sindh Government", "https://www.sindh.gov.pk/", &[]),
    ("Government of Pakistan", "https://www.pakistan.gov.pk/", &[]),
    ("Pakistan Meteorological Department", "https://www.pmd.gov.pk/", &["pmd", "weather pakistan"]),
    ("LESCO", "https://www.lesco.gov.pk/", &["lesco bill"]),
    ("IESCO", "https://www.iesco.com.pk/", &["iesco bill"]),
    ("K-Electric", "https://www.ke.com.pk/", &["ke", "kelectric"]),
    ("SNGPL", "https://www.sngpl.com.pk/", &["sui gas", "gas bill"]),
    ("SSGC", "https://www.ssgc.com.pk/", &[]),
    ("PTCL", "https://ptcl.com.pk/", &[]),
    ("Jazz", "https://jazz.com.pk/", &["mobilink"]),
    ("Zong", "https://www.zong.com.pk/", &[]),
    ("Ufone", "https://www.ufone.com/", &[]),
    ("Telenor Pakistan", "https://www.telenor.com.pk/", &["telenor"]),
    ("Nayatel", "https://nayatel.com/", &[]),
    ("StormFiber", "https://stormfiber.com/", &["storm fiber"]),
    ("Riphah International University", "https://www.riphah.edu.pk/", &["riphah"]),
    ("LUMS", "https://lums.edu.pk/", &[]),
    ("NUST", "https://nust.edu.pk/", &[]),
    ("FAST NUCES", "https://www.nu.edu.pk/", &["nuces", "fast university"]),
    ("COMSATS", "https://www.comsats.edu.pk/", &[]),
    ("University of the Punjab", "https://pu.edu.pk/", &["punjab university", "pu"]),
    ("Virtual University", "https://www.vu.edu.pk/", &["vu"]),
    ("Allama Iqbal Open University", "https://aiou.edu.pk/", &["aiou"]),
    ("Quaid-i-Azam University", "https://qau.edu.pk/", &["qau"]),
    ("GCU Lahore", "https://gcu.edu.pk/", &["government college university"]),
    ("UET Lahore", "https://www.uet.edu.pk/", &["uet"]),
    ("Aga Khan University", "https://www.aku.edu/", &["aku"]),
    ("NTS", "https://www.nts.org.pk/", &["national testing service"]),
    ("BISE Lahore", "https://www.biselahore.com/", &["lahore board"]),
    ("FBISE", "https://www.fbise.edu.pk/", &["federal board"]),
    ("PPSC", "https://www.ppsc.gop.pk/", &[]),
    ("FPSC", "https://www.fpsc.gov.pk/", &["css"]),
    ("Sabaq", "https://sabaq.pk/", &[]),
    ("Maqsad", "https://maqsad.io/", &[]),
    // Pakistan: news and sports
    ("Dawn", "https://www.dawn.com/", &["dawn news"]),
    ("Geo News", "https://www.geo.tv/", &["geo"]),
    ("Jang", "https://jang.com.pk/", &["daily jang"]),
    ("ARY News", "https://arynews.tv/", &["ary"]),
    ("Express Tribune", "https://tribune.com.pk/", &["tribune"]),
    ("Express News", "https://www.express.pk/", &[]),
    ("Samaa", "https://www.samaa.tv/", &["samaa tv"]),
    ("Dunya News", "https://dunyanews.tv/", &["dunya"]),
    ("The News", "https://www.thenews.com.pk/", &["the news international"]),
    ("Business Recorder", "https://www.brecorder.com/", &[]),
    ("Pakistan Today", "https://www.pakistantoday.com.pk/", &[]),
    ("Urdu Point", "https://www.urdupoint.com/", &[]),
    ("BBC Urdu", "https://www.bbc.com/urdu", &[]),
    ("PCB", "https://www.pcb.com.pk/", &["pakistan cricket board"]),
    ("PSL", "https://psl-t20.com/", &["pakistan super league"]),
    ("Cricbuzz", "https://www.cricbuzz.com/", &[]),
    ("ESPNcricinfo", "https://www.espncricinfo.com/", &["cricinfo", "espn cricinfo"]),
    ("Tapmad", "https://www.tapmad.com/", &[]),
    ("Tamasha", "https://tamashaweb.com/", &[]),
    // World news, weather, sport
    ("BBC", "https://www.bbc.com/", &["bbc news"]),
    ("CNN", "https://www.cnn.com/", &[]),
    ("Al Jazeera", "https://www.aljazeera.com/", &["aljazeera"]),
    ("Reuters", "https://www.reuters.com/", &[]),
    ("The Guardian", "https://www.theguardian.com/", &["guardian"]),
    ("The New York Times", "https://www.nytimes.com/", &["nytimes", "nyt"]),
    ("Bloomberg", "https://www.bloomberg.com/", &[]),
    ("Forbes", "https://www.forbes.com/", &[]),
    ("ESPN", "https://www.espn.com/", &[]),
    ("Weather.com", "https://weather.com/", &["the weather channel"]),
    ("AccuWeather", "https://www.accuweather.com/", &["accu weather"]),
    // Video, music, reading
    ("Netflix", "https://www.netflix.com/", &[]),
    ("Prime Video", "https://www.primevideo.com/", &["amazon prime"]),
    ("Disney+", "https://www.disneyplus.com/", &["disney plus", "hotstar"]),
    ("Spotify", "https://open.spotify.com/", &[]),
    ("SoundCloud", "https://soundcloud.com/", &["sound cloud"]),
    ("Vimeo", "https://vimeo.com/", &[]),
    ("Dailymotion", "https://www.dailymotion.com/", &["daily motion"]),
    ("IMDb", "https://www.imdb.com/", &[]),
    ("Crunchyroll", "https://www.crunchyroll.com/", &[]),
    ("Goodreads", "https://www.goodreads.com/", &[]),
    ("Medium", "https://medium.com/", &[]),
    ("Substack", "https://substack.com/", &[]),
    ("Archive.org", "https://archive.org/", &["internet archive", "wayback machine"]),
    ("Fandom", "https://www.fandom.com/", &[]),
    ("Letterboxd", "https://letterboxd.com/", &[]),
    ("Steam", "https://store.steampowered.com/", &[]),
    ("Epic Games", "https://store.epicgames.com/", &["epic games store"]),
    ("Roblox", "https://www.roblox.com/", &[]),
    ("Chess.com", "https://www.chess.com/", &["chess"]),
    ("Lichess", "https://lichess.org/", &[]),
    ("Monkeytype", "https://monkeytype.com/", &["monkey type", "typing test"]),
    ("Duolingo", "https://www.duolingo.com/", &[]),
    // Learning
    ("Coursera", "https://www.coursera.org/", &[]),
    ("Udemy", "https://www.udemy.com/", &[]),
    ("edX", "https://www.edx.org/", &[]),
    ("Khan Academy", "https://www.khanacademy.org/", &["khan"]),
    ("W3Schools", "https://www.w3schools.com/", &["w3 schools"]),
    ("freeCodeCamp", "https://www.freecodecamp.org/", &["free code camp"]),
    ("GeeksforGeeks", "https://www.geeksforgeeks.org/", &["gfg", "geeks for geeks"]),
    ("LeetCode", "https://leetcode.com/", &["leet code"]),
    ("HackerRank", "https://www.hackerrank.com/", &["hacker rank"]),
    ("Codeforces", "https://codeforces.com/", &[]),
    ("Kaggle", "https://www.kaggle.com/", &[]),
    ("Wolfram Alpha", "https://www.wolframalpha.com/", &["wolfram"]),
    ("Desmos", "https://www.desmos.com/calculator", &[]),
    ("Overleaf", "https://www.overleaf.com/", &["latex"]),
    ("ResearchGate", "https://www.researchgate.net/", &["research gate"]),
    ("arXiv", "https://arxiv.org/", &[]),
    ("Quizlet", "https://quizlet.com/", &[]),
    ("Chegg", "https://www.chegg.com/", &[]),
    ("Cambridge Dictionary", "https://dictionary.cambridge.org/", &["dictionary"]),
    ("Merriam-Webster", "https://www.merriam-webster.com/", &["merriam webster"]),
    ("Urban Dictionary", "https://www.urbandictionary.com/", &[]),
    ("Rekhta", "https://www.rekhta.org/", &["urdu poetry"]),
    ("Quran.com", "https://quran.com/", &["quran"]),
    ("Sunnah.com", "https://sunnah.com/", &["hadith", "sunnah"]),
    // Work and developers
    ("GitHub", "https://github.com/", &["git hub"]),
    ("GitLab", "https://gitlab.com/", &["git lab"]),
    ("Stack Overflow", "https://stackoverflow.com/", &["stackoverflow", "so"]),
    ("MDN Web Docs", "https://developer.mozilla.org/", &["mdn"]),
    ("npm", "https://www.npmjs.com/", &[]),
    ("PyPI", "https://pypi.org/", &["pip"]),
    ("crates.io", "https://crates.io/", &["crates", "cargo"]),
    ("docs.rs", "https://docs.rs/", &[]),
    ("Rust", "https://www.rust-lang.org/", &["rust lang"]),
    ("Python", "https://www.python.org/", &[]),
    ("Node.js", "https://nodejs.org/", &["node"]),
    ("React", "https://react.dev/", &["reactjs"]),
    ("Docker Hub", "https://hub.docker.com/", &["docker"]),
    ("Vercel", "https://vercel.com/", &[]),
    ("Netlify", "https://www.netlify.com/", &[]),
    ("Render", "https://render.com/", &[]),
    ("Supabase", "https://supabase.com/", &[]),
    ("Cloudflare", "https://dash.cloudflare.com/", &[]),
    ("AWS Console", "https://console.aws.amazon.com/", &["aws", "amazon web services"]),
    ("Azure Portal", "https://portal.azure.com/", &["azure"]),
    ("Oracle Cloud", "https://cloud.oracle.com/", &["oci"]),
    ("Replit", "https://replit.com/", &["repl it"]),
    ("CodePen", "https://codepen.io/", &["code pen"]),
    ("Figma", "https://www.figma.com/", &[]),
    ("Notion", "https://www.notion.com/", &["notion so"]),
    ("Trello", "https://trello.com/", &[]),
    ("Slack", "https://app.slack.com/", &[]),
    ("Zoom", "https://zoom.us/", &[]),
    ("Dropbox", "https://www.dropbox.com/", &["drop box"]),
    ("Mega", "https://mega.nz/", &[]),
    ("WeTransfer", "https://wetransfer.com/", &["we transfer"]),
    ("Calendly", "https://calendly.com/", &[]),
    ("Upwork", "https://www.upwork.com/", &["up work"]),
    ("Fiverr", "https://www.fiverr.com/", &[]),
    ("Freelancer", "https://www.freelancer.com/", &[]),
    ("Indeed", "https://www.indeed.com/", &[]),
    ("Glassdoor", "https://www.glassdoor.com/", &["glass door"]),
    ("Payoneer", "https://www.payoneer.com/", &[]),
    ("PayPal", "https://www.paypal.com/", &["pay pal"]),
    ("Wise", "https://wise.com/", &["transferwise"]),
    ("Binance", "https://www.binance.com/", &[]),
    ("TradingView", "https://www.tradingview.com/", &["trading view"]),
    ("Investing.com", "https://www.investing.com/", &["investing"]),
    ("Speedtest", "https://www.speedtest.net/", &["speed test", "ookla"]),
    ("Fast.com", "https://fast.com/", &["fast"]),
    ("VirusTotal", "https://www.virustotal.com/", &["virus total"]),
    ("Have I Been Pwned", "https://haveibeenpwned.com/", &["hibp", "pwned"]),
    ("iLovePDF", "https://www.ilovepdf.com/", &["i love pdf", "pdf"]),
    ("Smallpdf", "https://smallpdf.com/", &["small pdf"]),
    ("Photopea", "https://www.photopea.com/", &[]),
    ("TinyPNG", "https://tinypng.com/", &["tiny png"]),
    ("Booking.com", "https://www.booking.com/", &["booking"]),
    ("Airbnb", "https://www.airbnb.com/", &["air bnb"]),
    ("Tripadvisor", "https://www.tripadvisor.com/", &["trip advisor"]),
    ("Skyscanner", "https://www.skyscanner.net/", &["sky scanner"]),
    ("Emirates", "https://www.emirates.com/", &[]),
    ("Qatar Airways", "https://www.qatarairways.com/", &[]),
];

/// How many known sites are offered at most.
pub const OFFERED: usize = 3;

fn begins_a_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| !text[..i].chars().next_back().is_some_and(char::is_alphanumeric))
}

/// Known sites that fit what is typed: every word begins a word of the name, another name or the address.
/// Those whose name begins with what was typed come first.
pub fn find(text: &str) -> Vec<Suggestion> {
    let typed = text.trim().to_lowercase();
    let words: Vec<&str> = typed.split_whitespace().collect();
    if words.is_empty() || typed.contains("://") {
        return Vec::new();
    }
    let mut found: Vec<(bool, usize, &Site)> = Vec::new();
    for (i, site @ (name, url, other)) in SITES.iter().enumerate() {
        let name = name.to_lowercase();
        let address = short(url).to_lowercase();
        let fits = |text: &str| words.iter().all(|w| begins_a_word(text, w));
        let named = fits(&name) || other.iter().any(|o| fits(o));
        if named || address.starts_with(&typed) || fits(&address) {
            let first = name.starts_with(&typed) || other.iter().any(|o| o.starts_with(&typed)) || address.starts_with(&typed);
            found.push((first, i, site));
        }
    }
    found.sort_by_key(|(first, i, _)| (!first, *i));
    found.into_iter().take(OFFERED).map(|(_, _, (name, url, _))| Suggestion { url: url.to_string(), title: name.to_string(), bookmarked: false }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(text: &str) -> Vec<String> {
        find(text).into_iter().map(|s| s.url).collect()
    }

    #[test]
    fn the_real_site_is_found_by_its_name_or_another() {
        assert_eq!(urls("whats")[0], "https://web.whatsapp.com/");
        assert_eq!(urls("WhatsApp web")[0], "https://web.whatsapp.com/");
        assert_eq!(urls("twitter")[0], "https://x.com/");
        assert_eq!(urls("y")[0], "https://www.youtube.com/");
        assert_eq!(urls("gpt")[0], "https://chatgpt.com/");
        assert_eq!(urls("easy")[0], "https://easypaisa.com.pk/");
        assert_eq!(urls("drive")[0], "https://drive.google.com/");
        assert!(urls("zzqx").is_empty() && urls(" ").is_empty() && urls("https://youtube").is_empty());
        assert!(urls("e").len() <= OFFERED);
    }

    #[test]
    fn every_entry_is_well_formed_and_listed_once() {
        let mut seen = std::collections::HashSet::new();
        for (name, url, other) in SITES {
            assert!(url.starts_with("https://") && !url.contains(' '), "{url}");
            assert!(crate::input::parse(url).as_deref() == Some(*url), "{url}");
            assert!(seen.insert(*url), "{url} twice");
            assert!(!name.is_empty() && other.iter().all(|o| *o == o.to_lowercase()), "{name}");
        }
    }
}
