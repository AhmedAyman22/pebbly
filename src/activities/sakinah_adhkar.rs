//! Sakinah's adhkar: the morning's and the evening's, said in order, and the short ones for the
//! rest of the day. Only words from the Quran or from a hadith graded authentic or good, each with its
//! place and its count as the hadith gives them. The Quran's Arabic is the Tanzil project's Uthmani
//! text (tanzil.net), its English Pickthall's of 1930 (public domain); the hadiths' English is
//! Pebbly's own. The Arabic is always shown: it is what is said.

use crate::activities::sakinah::AdhkarSet;

/// One dhikr of the morning or the evening.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dhikr {
    /// The set it belongs to; `None`: both.
    only: Option<AdhkarSet>,
    /// How many times it is said.
    pub times: u32,
    pub quran: bool,
    pub arabic: &'static str,
    pub english: &'static str,
    /// Where it is from, in English and Arabic.
    pub source: (&'static str, &'static str),
}

const ADHKAR: [Dhikr; 19] = [
    Dhikr {
        only: None,
        times: 1,
        quran: true,
        arabic: "ٱللَّهُ لَآ إِلَٰهَ إِلَّا هُوَ ٱلْحَىُّ ٱلْقَيُّومُ لَا تَأْخُذُهُۥ سِنَةٌ وَلَا نَوْمٌ لَّهُۥ مَا فِى ٱلسَّمَٰوَٰتِ وَمَا فِى ٱلْأَرْضِ مَن ذَا ٱلَّذِى يَشْفَعُ عِندَهُۥٓ إِلَّا بِإِذْنِهِۦ يَعْلَمُ مَا بَيْنَ أَيْدِيهِمْ وَمَا خَلْفَهُمْ وَلَا يُحِيطُونَ بِشَىْءٍ مِّنْ عِلْمِهِۦٓ إِلَّا بِمَا شَآءَ وَسِعَ كُرْسِيُّهُ ٱلسَّمَٰوَٰتِ وَٱلْأَرْضَ وَلَا يَـُٔودُهُۥ حِفْظُهُمَا وَهُوَ ٱلْعَلِىُّ ٱلْعَظِيمُ",
        english: "Allah! There is no God save Him, the Alive, the Eternal. Neither slumber nor sleep overtaketh Him. Unto Him belongeth whatsoever is in the heavens and whatsoever is in the earth. Who is he that intercedeth with Him save by His leave? He knoweth that which is in front of them and that which is behind them, while they encompass nothing of His knowledge save what He will. His throne includeth the heavens and the earth, and He is never weary of preserving them. He is the Sublime, the Tremendous.",
        source: ("Quran 2:255, Ayat al-Kursi", "آية الكرسي · البقرة ٢٥٥"),
    },
    Dhikr {
        only: None,
        times: 3,
        quran: true,
        arabic: "بِسْمِ ٱللَّهِ ٱلرَّحْمَٰنِ ٱلرَّحِيمِ\nقُلْ هُوَ ٱللَّهُ أَحَدٌ ۝ ٱللَّهُ ٱلصَّمَدُ ۝ لَمْ يَلِدْ وَلَمْ يُولَدْ ۝ وَلَمْ يَكُن لَّهُۥ كُفُوًا أَحَدٌۢ",
        english: "In the name of Allah, the Beneficent, the Merciful.\nSay: He is Allah, the One! Allah, the eternally Besought of all! He begetteth not nor was begotten. And there is none comparable unto Him.",
        source: ("Quran 112, Al-Ikhlas · Abu Dawud 5082", "سورة الإخلاص · سنن أبي داود ٥٠٨٢"),
    },
    Dhikr {
        only: None,
        times: 3,
        quran: true,
        arabic: "بِسْمِ ٱللَّهِ ٱلرَّحْمَٰنِ ٱلرَّحِيمِ\nقُلْ أَعُوذُ بِرَبِّ ٱلْفَلَقِ ۝ مِن شَرِّ مَا خَلَقَ ۝ وَمِن شَرِّ غَاسِقٍ إِذَا وَقَبَ ۝ وَمِن شَرِّ ٱلنَّفَّٰثَٰتِ فِى ٱلْعُقَدِ ۝ وَمِن شَرِّ حَاسِدٍ إِذَا حَسَدَ",
        english: "In the name of Allah, the Beneficent, the Merciful.\nSay: I seek refuge in the Lord of the Daybreak From the evil of that which He created; From the evil of the darkness when it is intense, And from the evil of malignant witchcraft, And from the evil of the envier when he envieth.",
        source: ("Quran 113, Al-Falaq · Abu Dawud 5082", "سورة الفلق · سنن أبي داود ٥٠٨٢"),
    },
    Dhikr {
        only: None,
        times: 3,
        quran: true,
        arabic: "بِسْمِ ٱللَّهِ ٱلرَّحْمَٰنِ ٱلرَّحِيمِ\nقُلْ أَعُوذُ بِرَبِّ ٱلنَّاسِ ۝ مَلِكِ ٱلنَّاسِ ۝ إِلَٰهِ ٱلنَّاسِ ۝ مِن شَرِّ ٱلْوَسْوَاسِ ٱلْخَنَّاسِ ۝ ٱلَّذِى يُوَسْوِسُ فِى صُدُورِ ٱلنَّاسِ ۝ مِنَ ٱلْجِنَّةِ وَٱلنَّاسِ",
        english: "In the name of Allah, the Beneficent, the Merciful.\nSay: I seek refuge in the Lord of mankind, The King of mankind, The God of mankind, From the evil of the sneaking whisperer, Who whispereth in the hearts of mankind, Of the jinn and of mankind.",
        source: ("Quran 114, An-Nas · Abu Dawud 5082", "سورة الناس · سنن أبي داود ٥٠٨٢"),
    },
    Dhikr {
        only: Some(AdhkarSet::Morning),
        times: 1,
        quran: false,
        arabic: "أَصْبَحْنَا وَأَصْبَحَ الْمُلْكُ لِلَّهِ، وَالْحَمْدُ لِلَّهِ، لاَ إِلَهَ إلاَّ اللَّهُ وَحْدَهُ لاَ شَرِيكَ لَهُ، لَهُ الْمُلْكُ وَلَهُ الْحَمْدُ وَهُوَ عَلَى كُلِّ شَيْءٍ قَدِيرٌ، رَبِّ أَسْأَلُكَ خَيْرَ مَا فِي هَذَا الْيَوْمِ وَخَيْرَ مَا بَعْدَهُ، وَأَعُوذُ بِكَ مِنْ شَرِّ مَا فِي هَذَا الْيَوْمِ وَشَرِّ مَا بَعْدَهُ، رَبِّ أَعُوذُ بِكَ مِنَ الْكَسَلِ وَسُوءِ الْكِبَرِ، رَبِّ أَعُوذُ بِكَ مِنْ عَذَابٍ فِي النَّارِ وَعَذَابٍ فِي الْقَبْرِ",
        english: "We have reached the morning, and all dominion belongs to Allah. Praise be to Allah. There is no god but Allah, alone, with no partner. His is the dominion and His is the praise, and He has power over all things. My Lord, I ask You for the good of this day and the good of what follows it, and I seek refuge in You from the evil of this day and the evil of what follows it. My Lord, I seek refuge in You from laziness and the misery of old age. My Lord, I seek refuge in You from punishment in the Fire and punishment in the grave.",
        source: ("Sahih Muslim 2723", "صحيح مسلم ٢٧٢٣"),
    },
    Dhikr {
        only: Some(AdhkarSet::Evening),
        times: 1,
        quran: false,
        arabic: "أَمْسَيْنَا وَأَمْسَى الْمُلْكُ لِلَّهِ وَالْحَمْدُ لِلَّهِ لاَ إِلَهَ إِلاَّ اللَّهُ وَحْدَهُ لاَ شَرِيكَ لَهُ لَهُ الْمُلْكُ وَلَهُ الْحَمْدُ وَهُوَ عَلَى كُلِّ شَيْءٍ قَدِيرٌ رَبِّ أَسْأَلُكَ خَيْرَ مَا فِي هَذِهِ اللَّيْلَةِ وَخَيْرَ مَا بَعْدَهَا وَأَعُوذُ بِكَ مِنْ شَرِّ مَا فِي هَذِهِ اللَّيْلَةِ وَشَرِّ مَا بَعْدَهَا رَبِّ أَعُوذُ بِكَ مِنَ الْكَسَلِ وَسُوءِ الْكِبَرِ رَبِّ أَعُوذُ بِكَ مِنْ عَذَابٍ فِي النَّارِ وَعَذَابٍ فِي الْقَبْرِ",
        english: "We have reached the evening, and all dominion belongs to Allah. Praise be to Allah. There is no god but Allah, alone, with no partner. His is the dominion and His is the praise, and He has power over all things. My Lord, I ask You for the good of this night and the good of what follows it, and I seek refuge in You from the evil of this night and the evil of what follows it. My Lord, I seek refuge in You from laziness and the misery of old age. My Lord, I seek refuge in You from punishment in the Fire and punishment in the grave.",
        source: ("Sahih Muslim 2723", "صحيح مسلم ٢٧٢٣"),
    },
    Dhikr {
        only: Some(AdhkarSet::Morning),
        times: 1,
        quran: false,
        arabic: "اللَّهُمَّ بِكَ أَصْبَحْنَا، وَبِكَ أَمْسَيْنَا، وَبِكَ نَحْيَا، وَبِكَ نَمُوتُ، وَإِلَيْكَ النُّشُورُ",
        english: "O Allah, by You we reach the morning and by You we reach the evening, by You we live and by You we die, and to You is the rising.",
        source: ("Al-Adab al-Mufrad 1199", "الأدب المفرد ١١٩٩"),
    },
    Dhikr {
        only: Some(AdhkarSet::Evening),
        times: 1,
        quran: false,
        arabic: "اللَّهُمَّ بِكَ أَمْسَيْنَا، وَبِكَ أَصْبَحْنَا، وَبِكَ نَحْيَا، وَبِكَ نَمُوتُ، وَإِلَيْكَ الْمَصِيرُ",
        english: "O Allah, by You we reach the evening and by You we reach the morning, by You we live and by You we die, and to You is the return.",
        source: ("Al-Adab al-Mufrad 1199", "الأدب المفرد ١١٩٩"),
    },
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "اللَّهُمَّ أَنْتَ رَبِّي، لاَ إِلَهَ إِلاَّ أَنْتَ، خَلَقْتَنِي وَأَنَا عَبْدُكَ، وَأَنَا عَلَى عَهْدِكَ وَوَعْدِكَ مَا اسْتَطَعْتُ، أَعُوذُ بِكَ مِنْ شَرِّ مَا صَنَعْتُ، أَبُوءُ لَكَ بِنِعْمَتِكَ عَلَيَّ وَأَبُوءُ لَكَ بِذَنْبِي، فَاغْفِرْ لِي، فَإِنَّهُ لاَ يَغْفِرُ الذُّنُوبَ إِلاَّ أَنْتَ",
        english: "O Allah, You are my Lord. There is no god but You. You created me and I am Your servant, and I keep Your covenant and Your promise as best I can. I seek refuge in You from the evil of what I have done. I acknowledge Your favour to me and I acknowledge my sin, so forgive me, for no one forgives sins but You.",
        source: ("Sahih al-Bukhari 6306", "سيد الاستغفار · صحيح البخاري ٦٣٠٦"),
    },
    Dhikr {
        only: None,
        times: 3,
        quran: false,
        arabic: "اللَّهُمَّ عَافِنِي فِي بَدَنِي، اللَّهُمَّ عَافِنِي فِي سَمْعِي، اللَّهُمَّ عَافِنِي فِي بَصَرِي، لاَ إِلَهَ إِلاَّ أَنْتَ، اللَّهُمَّ إِنِّي أَعُوذُ بِكَ مِنَ الْكُفْرِ وَالْفَقْرِ، اللَّهُمَّ إِنِّي أَعُوذُ بِكَ مِنْ عَذَابِ الْقَبْرِ، لاَ إِلَهَ إِلاَّ أَنْتَ",
        english: "O Allah, give health to my body. O Allah, give health to my hearing. O Allah, give health to my sight. There is no god but You. O Allah, I seek refuge in You from disbelief and poverty. O Allah, I seek refuge in You from the punishment of the grave. There is no god but You.",
        source: ("Al-Adab al-Mufrad 701", "الأدب المفرد ٧٠١"),
    },
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "اللَّهُمَّ إِنِّي أَسْأَلُكَ الْعَافِيَةَ فِي الدُّنْيَا وَالْآخِرَةِ، اللَّهُمَّ إِنِّي أَسْأَلُكَ الْعَفْوَ وَالْعَافِيَةَ فِي دِينِي وَدُنْيَايَ، وَأَهْلِي وَمَالِي، اللَّهُمَّ اسْتُرْ عَوْرَاتِي، وَآمِنْ رَوْعَاتِي، اللَّهُمَّ احْفَظْنِي مِنْ بَيْنِ يَدَيَّ وَمِنْ خَلْفِي، وَعَنْ يَمِينِي وَعَنْ شِمَالِي، وَمِنْ فَوْقِي، وَأَعُوذُ بِعَظَمَتِكَ مِنْ أَنْ أُغْتَالَ مِنْ تَحْتِي",
        english: "O Allah, I ask You for well-being in this world and the next. O Allah, I ask You for pardon and well-being in my religion, my worldly life, my family and my wealth. O Allah, cover my faults and calm my fears. O Allah, guard me from in front and from behind, on my right and on my left, and from above, and I seek refuge in Your greatness from being taken from beneath.",
        source: ("Al-Adab al-Mufrad 1200", "الأدب المفرد ١٢٠٠"),
    },
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "اللَّهُمَّ فَاطِرَ السَّمَوَاتِ وَالأَرْضِ عَالِمَ الْغَيْبِ وَالشَّهَادَةِ رَبَّ كُلِّ شَيْءٍ وَمَلِيكَهُ أَشْهَدُ أَنْ لاَ إِلَهَ إِلاَّ أَنْتَ أَعُوذُ بِكَ مِنْ شَرِّ نَفْسِي وَشَرِّ الشَّيْطَانِ وَشِرْكِهِ",
        english: "O Allah, Creator of the heavens and the earth, Knower of the unseen and the seen, Lord and Owner of all things, I bear witness that there is no god but You. I seek refuge in You from the evil of my soul, and from the evil of Satan and his call to associate others with You.",
        source: ("Abu Dawud 5067", "سنن أبي داود ٥٠٦٧"),
    },
    Dhikr {
        only: None,
        times: 3,
        quran: false,
        arabic: "بِسْمِ اللَّهِ الَّذِي لاَ يَضُرُّ مَعَ اسْمِهِ شَيْءٌ فِي الأَرْضِ وَلاَ فِي السَّمَاءِ وَهُوَ السَّمِيعُ الْعَلِيمُ",
        english: "In the name of Allah, with whose name nothing on earth or in heaven can do harm, and He is the All-Hearing, the All-Knowing.",
        source: ("Abu Dawud 5088", "سنن أبي داود ٥٠٨٨"),
    },
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "يَا حَيُّ يَا قَيُّومُ بِرَحْمَتِكَ أَسْتَغِيثُ أَصْلِحْ لِي شَأْنِيَ كُلَّهُ وَلاَ تَكِلْنِي إِلَى نَفْسِي طَرْفَةَ عَيْنٍ",
        english: "O Ever-Living, O Sustainer of all, by Your mercy I seek help. Set right all my affairs, and do not leave me to myself for the blink of an eye.",
        source: ("Al-Hakim 1/545", "المستدرك للحاكم ١/٥٤٥"),
    },
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "لاَ إِلَهَ إِلاَّ اللَّهُ وَحْدَهُ لاَ شَرِيكَ لَهُ لَهُ الْمُلْكُ وَلَهُ الْحَمْدُ وَهُوَ عَلَى كُلِّ شَيْءٍ قَدِيرٌ",
        english: "There is no god but Allah, alone, with no partner. His is the dominion and His is the praise, and He has power over all things.",
        source: ("Abu Dawud 5077", "سنن أبي داود ٥٠٧٧"),
    },
    Dhikr {
        only: Some(AdhkarSet::Morning),
        times: 1,
        quran: false,
        arabic: "اللَّهُمَّ إِنِّي أَسْأَلُكَ عِلْمًا نَافِعًا، وَرِزْقًا طَيِّبًا، وَعَمَلاً مُتَقَبَّلاً",
        english: "O Allah, I ask You for knowledge that benefits, provision that is good, and deeds that are accepted.",
        source: ("Ibn Majah 925", "سنن ابن ماجه ٩٢٥"),
    },
    Dhikr {
        only: Some(AdhkarSet::Morning),
        times: 3,
        quran: false,
        arabic: "سُبْحَانَ اللَّهِ وَبِحَمْدِهِ عَدَدَ خَلْقِهِ وَرِضَا نَفْسِهِ وَزِنَةَ عَرْشِهِ وَمِدَادَ كَلِمَاتِهِ",
        english: "Glory and praise be to Allah, as many as His creation, as much as pleases Him, as heavy as His Throne, and as the ink of His words.",
        source: ("Sahih Muslim 2726", "صحيح مسلم ٢٧٢٦"),
    },
    Dhikr {
        only: Some(AdhkarSet::Evening),
        times: 3,
        quran: false,
        arabic: "أَعُوذُ بِكَلِمَاتِ اللَّهِ التَّامَّاتِ مِنْ شَرِّ مَا خَلَقَ",
        english: "I seek refuge in the perfect words of Allah from the evil of what He has created.",
        source: ("Sahih Muslim 2709 · at-Tirmidhi 3604", "صحيح مسلم ٢٧٠٩ · سنن الترمذي ٣٦٠٤"),
    },
    Dhikr {
        only: None,
        times: 100,
        quran: false,
        arabic: "سُبْحَانَ اللَّهِ وَبِحَمْدِهِ",
        english: "Glory and praise be to Allah.",
        source: ("Sahih Muslim 2692", "صحيح مسلم ٢٦٩٢"),
    },
];

/// Short enough for the pill.
const SHORT: [Dhikr; 9] = [
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "سُبْحَانَ اللَّهِ وَبِحَمْدِهِ، سُبْحَانَ اللَّهِ الْعَظِيمِ",
        english: "Glory and praise be to Allah, glory be to Allah the Almighty.",
        source: ("Sahih al-Bukhari 6682", "صحيح البخاري ٦٦٨٢"),
    },
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "سُبْحَانَ اللَّهِ وَالْحَمْدُ لِلَّهِ وَلاَ إِلَهَ إِلاَّ اللَّهُ وَاللَّهُ أَكْبَرُ",
        english: "Glory be to Allah, praise be to Allah, there is no god but Allah, and Allah is the greatest.",
        source: ("Sahih Muslim 2695", "صحيح مسلم ٢٦٩٥"),
    },
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "لاَ حَوْلَ وَلاَ قُوَّةَ إِلاَّ بِاللَّهِ",
        english: "There is no power and no strength except through Allah.",
        source: ("Sahih al-Bukhari 4205", "صحيح البخاري ٤٢٠٥"),
    },
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "سُبْحَانَ اللَّهِ وَبِحَمْدِهِ أَسْتَغْفِرُ اللَّهَ وَأَتُوبُ إِلَيْهِ",
        english: "Glory and praise be to Allah. I ask Allah for forgiveness and turn to Him.",
        source: ("Sahih Muslim 484", "صحيح مسلم ٤٨٤"),
    },
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "اللَّهُمَّ صَلِّ عَلَى مُحَمَّدٍ، وَعَلَى آلِ مُحَمَّدٍ",
        english: "O Allah, send blessings on Muhammad and on the family of Muhammad.",
        source: ("Sahih al-Bukhari 3370", "صحيح البخاري ٣٣٧٠"),
    },
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "لاَ إِلَهَ إِلاَّ اللَّهُ",
        english: "There is no god but Allah.",
        source: ("at-Tirmidhi 3383", "سنن الترمذي ٣٣٨٣"),
    },
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "حَسْبُنَا اللَّهُ وَنِعْمَ الْوَكِيلُ",
        english: "Allah is enough for us, and He is the best to trust in.",
        source: ("Sahih al-Bukhari 4563", "صحيح البخاري ٤٥٦٣"),
    },
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "يَا مُقَلِّبَ الْقُلُوبِ ثَبِّتْ قَلْبِي عَلَى دِينِكَ",
        english: "O Turner of hearts, keep my heart firm in Your religion.",
        source: ("at-Tirmidhi 2140", "سنن الترمذي ٢١٤٠"),
    },
    Dhikr {
        only: None,
        times: 1,
        quran: false,
        arabic: "لاَ إِلَهَ إِلاَّ أَنْتَ سُبْحَانَكَ إِنِّي كُنْتُ مِنَ الظَّالِمِينَ",
        english: "There is no god but You, glory be to You. I have been one of the wrongdoers.",
        source: ("at-Tirmidhi 3505", "سنن الترمذي ٣٥٠٥"),
    },
];

/// The morning's or the evening's, in the order they are said.
pub fn adhkar(set: AdhkarSet) -> Vec<&'static Dhikr> {
    ADHKAR.iter().filter(|d| d.only.is_none_or(|s| s == set)).collect()
}

/// The `n`th short dhikr, round and round.
pub fn short(n: usize) -> &'static Dhikr {
    &SHORT[n % SHORT.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_set_has_its_own_words() {
        let (m, e) = (adhkar(AdhkarSet::Morning), adhkar(AdhkarSet::Evening));
        assert_eq!((m.len(), e.len()), (16, 15));
        assert!(m.iter().any(|d| d.arabic.starts_with("أَصْبَحْنَا")) && !m.iter().any(|d| d.arabic.starts_with("أَمْسَيْنَا")));
        assert!(e.iter().any(|d| d.arabic.starts_with("أَمْسَيْنَا")) && !e.iter().any(|d| d.arabic.starts_with("أَصْبَحْنَا")));
    }

    #[test]
    fn every_dhikr_is_whole() {
        for d in ADHKAR.iter().chain(&SHORT) {
            assert!(d.times > 0 && !d.source.0.is_empty() && !d.source.1.is_empty(), "{}", d.arabic);
            assert!(d.english.ends_with('.'), "{}", d.english);
            assert!(!d.arabic.chars().any(|c| c.is_ascii_alphanumeric() || matches!(c, '"' | '{' | '\u{200F}')), "{}", d.arabic);
        }
        for d in &SHORT {
            assert!(d.arabic.chars().filter(|c| c.is_alphabetic() && !matches!(*c, '\u{64B}'..='\u{65F}' | '\u{670}')).count() <= 48, "fits the pill: {}", d.arabic);
        }
        assert_eq!(short(SHORT.len()), short(0));
    }
}
