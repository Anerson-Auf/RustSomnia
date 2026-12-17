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
        "MCP tools…" => "Инструменты MCP…",
        "Close MCP before restarting" => "Закройте MCP перед перезапуском",
        "MCP endpoint" => "Адрес сервера MCP",
        "Local executable" => "Полный путь к программе",
        "Server arguments" => "Аргументы сервера",
        "Use a trusted executable and a JSON array of strings. The process runs with your permissions. Avoid secrets in arguments." => {
            "Укажите доверенную программу и массив строк JSON. Она получит ваши права доступа. Не передавайте секреты в аргументах."
        }
        "Start server" => "Запустить сервер",
        "Start this local MCP server with your permissions? It can read and change files." => {
            "Запустить локальный сервер MCP с вашими правами? Он сможет читать и изменять файлы."
        }
        "Call this local tool with the displayed arguments? It may change files." => {
            "Вызвать локальный инструмент с этими параметрами? Он может изменить файлы."
        }
        "Refresh tools" => "Обновить список",
        "Enter an absolute path to a local executable" => {
            "Укажите полный путь к локальной программе"
        }
        "Enter arguments as a JSON array of strings" => {
            "Введите аргументы в виде массива строк JSON"
        }
        "Could not start the MCP server" => "Не удалось запустить сервер MCP",
        "MCP server stopped. Disconnect and start again" => {
            "Сервер остановлен. Отключитесь и запустите его заново"
        }
        "Tool list changed. Refresh before calling" => {
            "Список изменился. Обновите его перед вызовом"
        }
        "MCP reply exceeds 1 MiB" => "Ответ MCP превышает 1 МиБ",
        "Invalid MCP response" => "Некорректный ответ MCP",
        "Activity" => "Журнал",
        "Load profile" => "Загрузить профиль",
        "Save profile" => "Сохранить профиль",
        "Connection name" => "Имя подключения",
        "Connect with OAuth" => "Подключиться с OAuth",
        "Enter a connection name" => "Введите имя подключения",
        "Review connection settings" => "Проверьте параметры подключения",
        "Sign in on the active HTTP request first" => "Сначала войдите через активный HTTP-запрос",
        "Filter catalog" => "Фильтр каталога",
        "Refresh catalog" => "Обновить каталог",
        "Read resource" => "Прочитать ресурс",
        "Get prompt" => "Получить шаблон",
        "Catalog" => "Каталог",
        "Select an item to inspect its definition" => "Выберите элемент для просмотра",
        "Send this request to the connected MCP server?" => {
            "Отправить этот запрос подключённому серверу MCP?"
        }
        "Select a tool to view its input schema" => "Выберите инструмент для просмотра схемы",
        "Tool definition" => "Описание инструмента",
        "JSON arguments" => "Аргументы JSON",
        "Call tool" => "Вызвать инструмент",
        "Tool result" => "Результат вызова",
        "Waiting for MCP…" => "Ожидание ответа MCP…",
        "MCP timeout" => "Время ожидания MCP истекло",
        "MCP connection failed" => "Ошибка подключения к MCP",
        "MCP server refused the request" => "Сервер MCP отклонил запрос",
        "Call this tool with the displayed arguments? It may change remote data." => {
            "Вызвать инструмент с этими аргументами? Данные на сервере могут измениться."
        }
        "MCP session expired. Reconnect before calling again." => {
            "Сессия истекла. Подключитесь заново."
        }
        "Enter a JSON object" => "Введите объект JSON",
        "MCP server returned a JSON-RPC error" => "Сервер MCP вернул ошибку JSON-RPC",
        "Use an HTTPS endpoint or loopback IP without credentials, query or fragment" => {
            "Укажите HTTPS или локальный IP без данных входа, параметров и фрагмента"
        }
        "Previous tab" => "Предыдущая вкладка",
        "Paste cURL" => "Вставить cURL",
        "Import OpenAPI, Swagger, Postman or Insomnia…" => {
            "Импорт OpenAPI, Swagger, Postman или Insomnia…"
        }
        "Import specification from URL…" => "Импорт спецификации по URL…",
        "Generate code template…" => "Сгенерировать пример кода…",
        "Copy redacted cURL" => "Скопировать cURL без значений",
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
