CREATE TABLE platform_presentation_settings (
    name TEXT PRIMARY KEY CHECK (name IN (
        'theme_accent', 'site_logo', 'contact_info', 'doc_url', 'home_content',
        'compact_home_enabled', 'hide_ccs_import_button', 'table_default_page_size',
        'table_page_size_options', 'custom_menu_items', 'custom_endpoints'
    )),
    value TEXT NOT NULL
) STRICT;
