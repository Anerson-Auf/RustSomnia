//! Navigation, command palette and preference labels. Never translate user data.
thread_local! {pub(super) static RUSSIAN:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub(super) fn tr(text: &str) -> &str {
    if !RUSSIAN.get() {
        return text;
    }
    match text {
        "Use an interval of 1 ms to 24 h" => "Задайте интервал от 1 мс до 24 ч",
        "Repeat GET, HEAD or OPTIONS · 30s, 250ms, 1.5s, 2min" => {
            "Повтор GET, HEAD или OPTIONS · 30 с, 250 мс, 1,5 с, 2 мин"
        }
        "Request Runner" => "Серийный запуск HTTP",
        "Run folder…" => "Запустить папку…",
        "Iterations" => "Повторы",
        "Expected status" => "Ожидаемый статус",
        "Content-Type (optional)" => "Content-Type (необязательно)",
        "Use a status like 201, 2xx or 200-399" => "Укажите статус, например 201, 2xx или 200-399",
        "Use a media type like application/json" => "Укажите тип данных, например application/json",
        "Unexpected status" => "Другой статус",
        "Unexpected Content-Type" => "Другой Content-Type",
        "Concurrency" => "Параллельно",
        "Interval, ms" => "Интервал, мс",
        "Timeout, s" => "Тайм-аут, с",
        "Delay, ms" => "Задержка, мс",
        "Clear delay" => "Убрать задержку",
        "+ Delay" => "+ Задержка",
        "Wait before each start, ms" => "Задержка перед стартом · 250 мс, 1,5 с, 2 мин",
        "Concurrency 1 runs in order. Interval sets minimum spacing between starts." => {
            "При параллельности 1 запросы идут по очереди. Интервал задаёт минимальную паузу между стартами."
        }
        "Select all" => "Выбрать все",
        "Clear selection" => "Снять выбор",
        "Stop on error" => "Остановить при ошибке",
        "Run" => "Запустить",
        "Pause" => "Пауза",
        "Paused" => "Пауза",
        "Resume" => "Продолжить",
        "Stop" => "Остановить",
        "Stopped" => "Остановлено",
        "Finished" => "Завершено",
        "Running" => "В работе",
        "Minimize" => "Свернуть",
        "Errors" => "Ошибок",
        "Error" => "Ошибка",
        "Retry failed" => "Повторить неудачные",
        "New run" => "Новый запуск",
        "Diff" => "Сравнить",
        "View response" => "Открыть ответ",
        "Compare with selected response" => "Сравнить с выбранным ответом",
        "Export timings and statuses" => "Экспорт времени и статусов",
        "Preview memory limit reached" => "Лимит памяти для предпросмотра исчерпан",
        "Report saved" => "Отчёт сохранён",
        "Could not save report" => "Не удалось сохранить отчёт",
        "Open or save an HTTP request first" => "Сначала откройте или сохраните HTTP-запрос",
        "Select an HTTP request" => "Выберите HTTP-запрос",
        "Use 1–10,000 requests per run" => "За запуск можно отправить от 1 до 10 000 запросов",
        "Iterations must be 1–10,000" => "Укажите от 1 до 10 000 повторов",
        "Concurrency must be 1–32" => "Параллельно можно отправлять от 1 до 32 запросов",
        "Delay must be 0–86,400,000 ms" => "Укажите задержку от 0 до 86 400 000 мс",
        "Timeout must be 1–3600 s" => "Укажите тайм-аут от 1 до 3600 секунд",
        "Request unavailable" => "Запрос недоступен",
        "Check selected HTTP request URLs" => "Проверьте адреса выбранных HTTP-запросов",
        "Restore the original environment to retry" => "Для повтора вернитесь в исходное окружение",
        "potential writes" => "могут изменить данные",
        "Run against production?" => "Отправить запросы в production?",
        "Run requests that may change data?" => "Отправить запросы, которые могут изменить данные?",
        "Worker interrupted" => "Выполнение прервано",
        "Remove" => "Удалить",
        "Remove header" => "Удалить заголовок",
        "Remove row" => "Удалить строку",
        "Remove variable" => "Удалить переменную",
        "Include in request" => "Включить в запрос",
        "OAuth 2.0 · Sign in or disconnect" => "OAuth 2.0 · Войти или отключить",
        "Proxy and TLS certificates…" => "Прокси и сертификаты TLS…",
        "Preview resolved URL" => "Проверить итоговый URL",
        "Save JSONPath to environment on success" => "Сохранять JSONPath в окружение после успеха",
        "Start / stop periodic requests" => "Включить или остановить повторы",
        "Open PDF or audio in default viewer…" => "Открыть PDF или аудио…",
        "Query XML with XPath…" => "Поиск по XML через XPath…",
        "Settings" => "Настройки",
        "Keyboard shortcuts" => "Горячие клавиши",
        "Reopen closed tab" => "Открыть закрытую вкладку",
        "Pin / unpin tab" => "Закрепить или открепить вкладку",
        "Close other clean tabs" => "Закрыть остальные сохранённые вкладки",
        "Add / remove favorite" => "Добавить в избранное или убрать",
        "Favorites" => "Избранное",
        "Toggle Zen mode" => "Режим без отвлечений",
        "Maximize / restore response" => "Развернуть или свернуть ответ",
        "New request" => "Новый запрос",
        "Open request" => "Открыть запрос",
        "Focus URL" => "Перейти к URL",
        "Send or connect" => "Отправить или подключиться",
        "Cancel or disconnect" => "Отменить или отключиться",
        "Save request" => "Сохранить запрос",
        "Duplicate request" => "Дублировать запрос",
        "Rename request" => "Переименовать запрос",
        "Close tab" => "Закрыть вкладку",
        "Next tab" => "Следующая вкладка",
        "Previous tab" => "Предыдущая вкладка",
        "Paste cURL" => "Вставить cURL",
        "Import OpenAPI, Swagger, Postman or Insomnia…" => {
            "Импорт OpenAPI, Swagger, Postman или Insomnia…"
        }
        "Import specification from URL…" => "Импорт спецификации по URL…",
        "Generate code template…" => "Сгенерировать пример кода…",
        "Copy redacted cURL" => "Скопировать cURL без значений",
        "Git sync" => "Синхронизация Git",
        "Git conflict" => "Конфликт Git",
        "Git paused" => "Git приостановлен",
        "Syncing…" => "Синхронизация…",
        "Sync name" => "Имя ветки",
        "Git repository" => "Репозиторий Git",
        "Shared encryption key" => "Общий ключ шифрования",
        "New key" => "Создать ключ",
        "Copy key" => "Копировать ключ",
        "Sync now" => "Синхронизировать",
        "Enable encrypted sync" => "Включить синхронизацию с шифрованием",
        "Stop sync" => "Остановить",
        "Use remote" => "Взять из Git",
        "Keep local" => "Оставить локальную версию",
        "Published" => "Отправлено",
        "Received" => "Получено",
        "Up to date" => "Изменений нет",
        "Continue" => "Продолжить",
        "Sync stopped" => "Синхронизация остановлена",
        "Both copies changed. Choose which to keep. Remote commit" => {
            "Обе копии изменились. Выберите версию. Коммит в Git"
        }
        "Use a trusted HTTPS remote or an absolute local bare repository path." => {
            "Укажите адрес доверенного репозитория по HTTPS или полный путь к локальному bare-репозиторию."
        }
        "Save a copy of the key before leaving this workspace" => {
            "Сохраните ключ перед сменой рабочего пространства"
        }
        "Key copied. Save it privately and clear your clipboard" => {
            "Ключ скопирован. Сохраните его в безопасном месте и очистите буфер обмена"
        }
        "Every 20 seconds, publish saved collections and apply incoming changes. Anyone with the key can read and change requests, including inline credentials. Environments and history stay local." => {
            "Каждые 20 секунд приложение отправляет сохранённые коллекции и применяет изменения из Git. Владелец ключа может читать и менять запросы, включая пароли в них. Окружения и история остаются на устройстве."
        }
        "Closing this dialog keeps sync active. Switching workspaces stops sync and forgets the key." => {
            "После закрытия окна синхронизация продолжится. При смене пространства она остановится, а ключ будет забыт."
        }
        "Invalid sync key or snapshot" => "Неверный ключ или повреждённые данные",
        "Enter a trusted HTTPS Git URL or absolute local repository path" => {
            "Укажите доверенный HTTPS-адрес Git или полный путь к локальному репозиторию"
        }
        "Invalid Git URL" => "Неверный адрес Git",
        "Do not include credentials, query or fragment in Git URL" => {
            "Уберите из адреса Git учётные данные, параметры и фрагмент"
        }
        "Use letters, digits, underscores or hyphens for the sync name" => {
            "Используйте латинские буквы, цифры, дефис или подчёркивание"
        }
        "Sync limit is 16 MiB and 10000 items" => {
            "Лимит синхронизации составляет 16 МиБ и 10 000 элементов"
        }
        "Remove file attachments before syncing this workspace" => {
            "Для синхронизации удалите вложенные файлы из запросов"
        }
        "Remote branch was removed. Sync paused" => "Ветка удалена. Синхронизация приостановлена",
        "Remote history changed. Sync paused" => {
            "История ветки изменилась. Синхронизация приостановлена"
        }
        "Save a collection or connect to a populated branch" => {
            "Сохраните коллекцию или подключитесь к ветке с данными"
        }
        "Git operation failed. Check access and connectivity" => {
            "Ошибка Git. Проверьте подключение и права доступа"
        }
        "Use a dedicated RustSomnia branch" => "Выберите отдельную ветку для RustSomnia",
        "Set your global Git name and email before publishing" => {
            "Укажите имя и почту в глобальных настройках Git"
        }
        "Install Git and add it to PATH" => "Установите Git и добавьте его в PATH",
        "Git timed out" => "Истекло время ожидания Git",
        "Branch changed during sync. Retry" => {
            "Ветка изменилась во время синхронизации. Повторите попытку"
        }
        "Push rejected. Check permissions or sync again" => {
            "Git отклонил отправку. Проверьте права или повторите синхронизацию"
        }
        "Cannot read sync state" => "Не удалось прочитать состояние синхронизации",
        "Cannot save sync state" => "Не удалось сохранить состояние синхронизации",
        "Waiting for saved tabs and an idle workspace" => {
            "Сохраните вкладки и завершите запросы, чтобы получить изменения"
        }
        "Applying remote revision" => "Применение изменений из Git",
        "Replace saved collections with the remote copy? Local changes will be lost." => {
            "Заменить коллекции версией из Git? Локальные изменения будут потеряны."
        }
        "Publish local collections as the next revision of this branch?" => {
            "Отправить локальные коллекции в эту ветку новым коммитом?"
        }
        "Export collection template for Git…" => "Экспортировать шаблон коллекции для Git…",
        "Export saved HTTP templates?" => "Экспортировать сохранённые HTTP-запросы?",
        "Literal values become variables. Streams and file requests are omitted. Include names only after checking them for sensitive text." => {
            "Вместо значений будут переменные. Запросы с файлами и потоки пропускаются. Перед включением имён убедитесь, что в них нет секретов."
        }
        "Hide names" => "Скрыть имена",
        "Include names" => "Включить имена",
        "Exported" => "Экспортировано",
        "Could not export collection" => "Не удалось экспортировать коллекцию",
        "No saved HTTP requests to export" => "Нет сохранённых HTTP-запросов для экспорта",
        "Collection template is too large" => "Шаблон коллекции слишком большой",
        "Format JSON" => "Форматировать JSON",
        "Query JSON response…" => "Поиск по JSON…",
        "Compare with history" => "Сравнить с историей",
        "Recent responses" => "Последние ответы",
        "Environments" => "Окружения",
        "Manage session cookies" => "Управление cookies",
        "Insert variable" => "Вставить переменную",
        "Switch workspace" => "Сменить рабочее пространство",
        "New folder" => "Новая папка",
        "Move to folder" => "Переместить в папку",
        "Delete request…" => "Удалить запрос…",
        "Extract URL query into Params" => "Перенести параметры URL в Params",
        "Toggle sidebar" => "Боковая панель",
        "Toggle response layout" => "Изменить расположение ответа",
        "Request timeout" => "Таймаут запроса",
        "Copy response page" => "Скопировать страницу ответа",
        "Save response body" => "Сохранить тело ответа",
        "Check for updates" => "Проверить обновления",
        "Command palette" => "Палитра команд",
        "Commands" => "Команды",
        "Commands  ▾" => "Команды  ▾",
        "Switch" => "Сменить",
        "Find" => "Поиск",
        "History" => "История",
        "+ Folder" => "+ Папка",
        "Open a saved request" => "Открыть сохранённый запрос",
        "Import file" => "Импорт",
        "Browse requests" => "Выбор запросов",
        "Add" => "Добавить",
        "Update" => "Обновить",
        "Unchanged" => "Без изменений",
        "Link only" => "Только связать",
        "Method / URL" => "Метод / URL",
        "Name" => "Имя",
        "Query" => "Параметры",
        "Repeated operation IDs" => "Число повторяющихся operationId",
        "Check the method and path before importing" => "Проверьте метод и путь перед импортом",
        "Choose match" => "Выбрать совпадение",
        "Choose an existing request" => "Выберите существующий запрос",
        "All matches are already linked" => "Все совпадения уже связаны с другими операциями",
        "Keep local edits" => "Сохранить правки",
        "Kept outside the spec" => "Сохранено вне схемы",
        "Update current" => "Обновить текущее",
        "Finish requests and save drafts before updating" => {
            "Перед обновлением завершите запросы и сохраните черновики"
        }
        "Updated. Open edits were kept" => "Обновлено. Правки на вкладках сохранены",
        "Existing environment and local edits stay in place" => {
            "Окружение и локальные правки сохранятся"
        }
        "Apply selected" => "Применить выбранное",
        "Filter by method, path, name or folder" => "Поиск по методу, пути, названию или папке",
        "Only matches" => "Только найденные",
        "Add matches" => "Добавить найденные",
        "No matches" => "Ничего не найдено",
        "Found" => "Найдено",
        "Selected" => "Выбрано",
        "Skipped" => "Пропущено",
        "Import selected" => "Импортировать",
        "New workspace" => "Новое рабочее пространство",
        "Check authentication and variables before sending." => {
            "Проверьте авторизацию и переменные перед отправкой."
        }
        "Close the current dialog and retry the import" => {
            "Закройте текущее окно и повторите импорт"
        }
        "Import cancelled" => "Импорт отменён",
        "Side by side" => "Рядом",
        "Stack" => "Друг под другом",
        "Exit Zen" => "Выйти из Zen",
        "Restore" => "Вернуть",
        "Save" => "Сохранить",
        "Saved" => "Сохранено",
        "Cancel" => "Отмена",
        "Saving…" => "Сохранение…",
        "Ready" => "Готово",
        "Send  ↵" => "Отправить  ↵",
        "Connect" => "Подключить",
        "Disconnect" => "Отключить",
        "Compare" => "Сравнить",
        "Copy" => "Копия",
        "Format" => "Формат",
        "No environment" => "Без окружения",
        "Settings · Search preferences" => "Настройки · Поиск",
        "Keyboard shortcuts · Select to change" => "Горячие клавиши · Выбери команду",
        "General · Request timeout" => "Основные · Таймаут запроса",
        "Keyboard · Customize shortcuts" => "Клавиатура · Изменить сочетания",
        "Keyboard · Reset shortcuts" => "Клавиатура · Сбросить сочетания",
        "Session · Restore tabs" => "Сессия · Восстановление вкладок",
        "Session · Recover drafts" => "Сессия · Восстановление черновиков",
        "Privacy · Keep request history" => "Приватность · История запросов",
        "Privacy · Clear history…" => "Приватность · Очистить историю…",
        "Safety · Confirm writes to production" => "Подтверждать изменения в production",
        "Layout · Show sidebar" => "Вид · Боковая панель",
        "Layout · Stack response" => "Вид · Ответ под запросом",
        "Appearance · Theme" => "Вид · Тема",
        "Appearance · Compact rows" => "Вид · Компактные строки",
        "Appearance · Reset zoom" => "Вид · Сбросить масштаб",
        "History · Filter by URL, method, status or UTC date" => {
            "История · URL, метод, статус или дата UTC"
        }
        "Request actions" => "Действия с запросом",
        "Toggle request tools" => "Показать или скрыть инструменты запроса",
        "Close request tools" => "Скрыть инструменты запроса",
        "Tools" => "Инструменты",
        "Actions" => "Действия",
        "REQUEST" => "ЗАПРОС",
        "RUN" => "ЗАПУСК",
        "SETTINGS" => "НАСТРОЙКИ",
        "EXPORT" => "ЭКСПОРТ",
        "Duplicate" => "Дублировать",
        "Rename" => "Переименовать",
        "Run series" => "Запустить серию",
        "Repeat on timer" => "Повтор по таймеру",
        "Stop polling" => "Остановить повторы",
        "Polling stopped" => "Повторы остановлены",
        "Proxy and TLS" => "Прокси и TLS",
        "Save to variable" => "Записать в переменную",
        "Generate code" => "Сгенерировать код",
        "Copy cURL" => "Скопировать cURL",
        "Copied cURL template. Check the URL path before sharing." => {
            "Шаблон cURL скопирован. Перед отправкой проверьте путь в URL."
        }
        "Open a request first" => "Сначала откройте запрос",
        "Delete request" => "Удалить запрос",
        "Close draft" => "Закрыть черновик",
        "Pin tab" => "Закрепить вкладку",
        "Unpin tab" => "Открепить вкладку",
        "Add to favorites" => "Добавить в избранное",
        "Remove from favorites" => "Убрать из избранного",
        "Added to favorites" => "Добавлено в избранное",
        "Removed from favorites" => "Убрано из избранного",
        "HTTP requests only" => "Только для HTTP-запросов",
        "Save the request first" => "Сначала сохраните запрос",
        "Select an environment first" => "Сначала выберите окружение",
        "Polling is available for GET, HEAD and OPTIONS" => {
            "Повторы доступны для GET, HEAD и OPTIONS"
        }
        "Folder actions" => "Действия с папкой",
        "New subfolder" => "Новая подпапка",
        "Rename folder" => "Переименовать папку",
        "Delete empty folder…" => "Удалить пустую папку…",
        "Request defaults…" => "Настройки запросов…",
        "New environment…" => "Новое окружение…",
        "New workspace…" => "Новое пространство…",
        "All commands" => "Все команды",
        "Defaults" => "По умолчанию",
        "All workspaces" => "Все пространства",
        "Loading workspace…" => "Загрузка пространства…",
        "Could not load request details" => "Не удалось загрузить данные запроса",
        "Could not load workspace" => "Не удалось загрузить пространство",
        "Workspace switch cancelled" => "Переход отменён",
        "✓ On" => "✓ Вкл",
        "Off" => "Выкл",
        "Close  Esc" => "Закрыть  Esc",
        "Unsaved" => "Есть изменения",
        "Params" => "Параметры",
        "Headers" => "Заголовки",
        "Body" => "Тело",
        "Body type" => "Тип тела запроса",
        "None" => "Нет",
        "Form" => "Форма",
        "Binary" => "Файл",
        "Auth" => "Доступ",
        "Timeline" => "Время",
        "Ctrl+F to find" => "Поиск Ctrl+F",
        "Click a branch to expand" => "Нажмите на ветку, чтобы раскрыть",
        "Tree" => "Дерево",
        "Image" => "Картинка",
        "Pretty" => "Формат",
        "Raw" => "Исходник",
        "Matches" => "Найдено",
        "No matching items" => "Совпадений нет",
        "Type to filter…" => "Поиск…",
        "Send a request to see its response." => "Отправь запрос, чтобы увидеть ответ.",
        "Response" => "Ответ",
        "Sending request" => "Отправка запроса",
        "Request stopped" => "Запрос остановлен",
        "No closed requests to restore" => "Нет закрытых запросов",
        "↑ ↓  Select      Enter  Open      Esc  Close" => {
            "↑ ↓  Выбор      Enter  Открыть      Esc  Закрыть"
        }
        _ => text,
    }
}
