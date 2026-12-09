pub fn tr(text: &'static str) -> &'static str {
    if !crate::settings::russian() {
        return text;
    }
    match text {
        "Refresh list" => "Обновить список",
        "ARTISTS YOU SHOULD FOLLOW" => "РЕКОМЕНДУЕМЫЕ АРТИСТЫ",
        "Search" => "Поиск",
        "Search or paste a link" => "Поиск или ссылка",
        "LATEST COMMENTS" => "ПОСЛЕДНИЕ КОММЕНТАРИИ",
        "FANS ALSO LIKE" => "ФАНАТЫ ТАКЖЕ СЛУШАЮТ",
        "Refresh" => "Обновить",
        "Library" => "Библиотека",
        "Overview" => "Обзор",
        "Stations" => "Станции",
        "History" => "История",
        "Liked stations" => "Станции в лайках",
        "Hear the tracks you've liked:" => "Треки, которые вам понравились:",
        "Hear the tracks you've played:" => "Треки, которые вы слушали:",
        "Hear your own playlists and the playlists you've liked:" => {
            "Ваши плейлисты и те, что вам понравились:"
        }
        "Hear the albums you've liked:" => "Альбомы, которые вам понравились:",
        "Hear the stations you've liked:" => "Станции, которые вам понравились:",
        "Hear what the people you follow have posted:" => "Люди, на которых вы подписаны:",
        "Recently played:" => "Недавно прослушано:",
        "Filter" => "Фильтр",
        "Grid" => "Плиткой",
        "List" => "Списком",
        "Edit" => "Изменить",
        "Edit profile" => "Редактировать профиль",
        "Edit banner" => "Изменить баннер",
        "Display name" => "Имя на сайте",
        "Profile URL" => "Ссылка на профиль",
        "First name" => "Имя",
        "Last name" => "Фамилия",
        "City" => "Город",
        "Country code" => "Код страны",
        "Bio" => "О себе",
        "Save changes" => "Сохранить",
        "Cancel" => "Отмена",
        "Saving..." => "Сохраняем...",
        "Couldn't save changes." => "Не удалось сохранить.",
        "Link copied" => "Ссылка скопирована",
        "Share" => "Поделиться",
        "Drag to move, scroll to zoom. 1240 \u{d7} 260" => {
            "Перетаскивайте, чтобы сдвинуть, колесо меняет масштаб. 1240 \u{d7} 260"
        }
        "Created" => "Созданные",
        "Liked" => "Понравившиеся",
        "Checking..." => "Проверяем...",
        "This URL is available" => "Адрес свободен",
        "This URL is already taken" => "Этот адрес уже занят",
        "Use only letters, numbers, - and _" => "Только латиница, цифры, - и _",
        "Uploading..." => "Загружаем...",
        "Couldn't upload the image." => "Не удалось загрузить изображение.",
        "bass boost" => "басс буст",
        "max 100% for this track" => "макс. 100% для этого трека",
        "Follow" => "Подписаться",
        "View all" => "Все",
        "Nothing here yet." => "Здесь пока пусто.",
        "Your feed is empty. Follow some artists on SoundCloud." => {
            "Лента пуста. Подпишитесь на артистов в SoundCloud."
        }
        "NEW TRACKS" => "НОВЫЕ ТРЕКИ",
        "This profile is unavailable." => "Профиль недоступен.",
        "Hear the latest posts from the people you\u{2019}re following:" => {
            "Свежие публикации тех, на кого вы подписаны:"
        }
        "Feed" => "Лента",
        "Write a comment" => "Написать комментарий",
        "Try again" => "Повторить",
        "Home" => "Главная",
        "Check the connection and try again." => "Проверьте подключение и попробуйте снова.",
        "Related tracks" => "Похожие треки",
        "Follow back" => "Подписаться в ответ",
        "Can't play this track" => "Не удалось воспроизвести трек",
        "Protected by the rights holder" => "Защищён правообладателем (DRM)",
        "DRM track: turn on DRM support in settings" => {
            "DRM-трек: включите поддержку DRM в настройках"
        }
        "RECENT FOLLOWERS" => "НОВЫЕ ПОДПИСЧИКИ",
        "New tracks and reposts from people you follow." => {
            "Новые треки и репосты от ваших подписок."
        }
        "Sign in to see your feed" => "Войдите, чтобы увидеть ленту",
        "Show more" => "Показать больше",
        "Show less" => "Свернуть",
        "Loading\u{2026}" => "Загрузка\u{2026}",
        "Your likes" => "Ваши лайки",
        "Find in likes" => "Поиск по лайкам",
        "unavailable" => "недоступны",
        "Shuffle" => "Перемешать",
        "Couldn't load your likes." => "Не удалось загрузить лайки.",
        "Loading more\u{2026}" => "Загружаем ещё\u{2026}",
        "Details" => "Описание",
        "Notifications" => "Уведомления",
        "Recently played" => "Недавно прослушанные",
        "All notifications" => "Все уведомления",
        "Confirm you're human" => "Подтвердите, что вы человек",
        "Settings" => "Настройки",
        "Following" => "Подписки",
        "Like" => "Нравится",
        "Title copied" => "Название скопировано",
        "No notifications yet." => "Уведомлений пока нет.",
        "View all notifications" => "Все уведомления",
        "Sign in" => "Войти",
        "Log out" => "Выйти",
        "Previous" => "Предыдущий",
        "Play" => "Играть",
        "Pause" => "Пауза",
        "Next" => "Следующий",
        "Likes" => "Лайки",
        "Reposts" => "Репосты",
        "Playlists" => "Плейлисты",
        "Albums" => "Альбомы",
        "Tracks" => "Треки",
        "Popular tracks" => "Популярные треки",
        "All" => "Все",
        "People" => "Люди",
        "Listening history" => "История прослушивания",
        "Followers" => "Подписчики",
        "ARTISTS FEATURED" => "УЧАСТНИКИ",
        "This track is unavailable." => "Трек недоступен.",
        "Copy link" => "Копировать ссылку",
        "Copied" => "Скопировано",
        "LISTENING HISTORY" => "ИСТОРИЯ ПРОСЛУШИВАНИЯ",
        "TRACKS" => "ТРЕКОВ",
        "TRACK" => "ТРЕК",
        "This playlist is unavailable." => "Плейлист недоступен.",
        "Mentions" => "Упоминания",
        "Comments" => "Комментарии",
        "Follows" => "Подписки",
        "Nothing found." => "Ничего не найдено.",
        "January" => "января",
        "February" => "февраля",
        "March" => "марта",
        "April" => "апреля",
        "May" => "мая",
        "June" => "июня",
        "July" => "июля",
        "August" => "августа",
        "September" => "сентября",
        "October" => "октября",
        "November" => "ноября",
        "December" => "декабря",
        "started following you" => "подписался(-ась) на вас",
        "just now" => "только что",
        "WebView2 is not available on this PC." => "На этом ПК нет WebView2.",
        "Show" => "Показать",
        "Quit" => "Выход",
        "Streamer mode" => "Режим стримера",
        "Found" => "Найдено:",
        "Newest" => "Новые",
        "Oldest" => "Старые",
        "Track time" => "По времени трека",
        "Reply" => "Ответить",
        _ => text,
    }
}

pub fn ru() -> bool {
    crate::settings::russian()
}

pub fn noun(count: u64, plural: &'static str) -> &'static str {
    let (one, forms): (&'static str, [&'static str; 3]) = match plural {
        "plays" => ("play", ["прослушивание", "прослушивания", "прослушиваний"]),
        "comments" => ("comment", ["комментарий", "комментария", "комментариев"]),
        "reposts" => ("repost", ["репост", "репоста", "репостов"]),
        "followers" => ("follower", ["подписчик", "подписчика", "подписчиков"]),
        "following" => ("following", ["подписка", "подписки", "подписок"]),
        "tracks" => ("track", ["трек", "трека", "треков"]),
        "likes" => ("like", ["лайк", "лайка", "лайков"]),
        "playlists" => ("playlist", ["плейлист", "плейлиста", "плейлистов"]),
        "people" => ("person", ["человек", "человека", "человек"]),
        _ => (plural, [plural, plural, plural]),
    };
    if !ru() {
        return if count == 1 { one } else { plural };
    }
    match (count % 10, count % 100) {
        (1, tail) if tail != 11 => forms[0],
        (2..=4, tail) if !(12..=14).contains(&tail) => forms[1],
        _ => forms[2],
    }
}

pub fn shelf(title: &str) -> String {
    if !ru() {
        return title.to_owned();
    }
    let exact = match title.to_lowercase().as_str() {
        "recently played" => Some("Недавно прослушанные"),
        "your likes" => Some("Ваши лайки"),
        "play it back" => Some("Слушать снова"),
        "more of what you like" => Some("Больше того, что вам нравится"),
        "albums for you" => Some("Альбомы для вас"),
        "liked by" => Some("Понравилось"),
        "discover with stations" => Some("Открывайте со станциями"),
        "curated by soundcloud" => Some("Подборки SoundCloud"),
        "made for you" => Some("Сделано для вас"),
        "artists to watch out for" => Some("Артисты, за которыми стоит следить"),
        "trending by genre" => Some("В тренде по жанрам"),
        "trending music" => Some("Музыка в тренде"),
        "your mixes" => Some("Ваши миксы"),
        "new releases" => Some("Новые релизы"),
        "daily drops" => Some("Ежедневные подборки"),
        "weekly wave" => Some("Волна недели"),
        "charts" | "top 50" => Some("Чарты"),
        "playlists for you" => Some("Плейлисты для вас"),
        "suggested tracks" => Some("Рекомендуемые треки"),
        "your history" => Some("Ваша история"),
        _ => None,
    };
    if let Some(text) = exact {
        return text.to_owned();
    }
    for (prefix, ru_prefix) in [
        ("Mixed for ", "Миксы для "),
        ("Made for ", "Сделано для "),
        ("Liked by ", "Понравилось "),
        ("Because you liked ", "Потому что вам понравилось "),
        ("Because you listened to ", "Потому что вы слушали "),
        ("More like ", "Похожее на "),
        ("Trending in ", "В тренде: "),
        ("New in ", "Новое в "),
    ] {
        if let Some(rest) = title
            .get(..prefix.len())
            .filter(|head| head.eq_ignore_ascii_case(prefix))
            .and_then(|_| title.get(prefix.len()..))
        {
            return format!("{ru_prefix}{rest}");
        }
    }
    title.to_owned()
}
