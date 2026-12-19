use super::*;

/// The names and folders of each call in `php` whose template is known.
fn sites(php: &str) -> Vec<(Vec<String>, Vec<String>)> {
    render_sites(php)
        .into_iter()
        .map(|site| (site.names, site.folders))
        .collect()
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[test]
fn a_call_is_looked_up_in_woocommerces_folders_by_default() {
    let php = "<?php\nwc_get_template('cart/cart.php');\n\\wc_get_template_html('emails/x.php', [], '', '');\n";
    assert_eq!(
        sites(php),
        [
            (
                strings(&["cart/cart.php"]),
                strings(&["woocommerce", "templates"])
            ),
            (
                strings(&["emails/x.php"]),
                strings(&["woocommerce", "templates"])
            ),
        ]
    );
}

#[test]
fn a_call_names_its_own_folders() {
    let php = r#"<?php
wc_get_template('card.php', [], 'acme-shop/', plugin_dir_path(__FILE__) . 'views/partials/');
wc_get_template('card.php', [], $path, ACME_TEMPLATES);
wc_get_template(template_name: 'named.php', default_path: __DIR__ . '/../views/');
"#;
    assert_eq!(
        sites(php),
        [
            (
                strings(&["card.php"]),
                strings(&["acme-shop", "views/partials"])
            ),
            (strings(&["named.php"]), strings(&["woocommerce", "views"])),
        ]
    );
}

#[test]
fn a_property_names_the_templates_its_class_assigns_it() {
    let php = r#"<?php
class Email {
    public $template_plain = 'emails/plain/x.php';
    public function __construct() {
        $this->template_html = 'emails/x.php';
    }
    public function html() { return wc_get_template_html($this->template_html, []); }
    public function plain() { return wc_get_template_html($this->template_plain, []); }
}
class Other {
    public function __construct() { $this->template_html = 'emails/other.php'; }
}
"#;
    assert_eq!(
        sites(php),
        [
            (
                strings(&["emails/x.php"]),
                strings(&["woocommerce", "templates"])
            ),
            (
                strings(&["emails/plain/x.php"]),
                strings(&["woocommerce", "templates"])
            ),
        ]
    );
}

#[test]
fn a_call_whose_template_is_unknown_is_left_out() {
    let php = "<?php\nwc_get_template($name);\nwc_get_template('');\nAcme\\wc_get_template('x.php');\n$this->wc_get_template('x.php');\n";
    assert!(sites(php).is_empty());
}

#[test]
fn a_call_renders_the_file_under_one_of_its_folders() {
    let site = RenderSite {
        offset: 0,
        names: strings(&["emails/x.php"]),
        folders: strings(&["woocommerce", "views/partials"]),
    };
    assert!(site.renders("/site/wp-content/themes/t/woocommerce/emails/x.php"));
    assert!(site.renders("/plugin/views/partials/emails/x.php"));
    assert!(!site.renders("/plugin/partials/emails/x.php"));
    assert!(!site.renders("/site/my-woocommerce/emails/x.php"));
    assert!(!site.renders("/site/woocommerce/emails/xx.php"));
    assert!(!site.renders("/site/woocommerce/other-emails/x.php"));
}
