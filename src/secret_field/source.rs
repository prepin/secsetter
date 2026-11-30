use serde::{Deserialize, Serialize};
use url::{Url, form_urlencoded};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Source {
    pub fnox: String,
    base_url: String,
    query_param: String,
}

impl Source {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.fnox.trim().is_empty() || self.fnox.chars().any(char::is_control) {
            return Err("source.fnox must be a non-blank secret name without control characters");
        }
        if self.query_param.trim().is_empty() || self.query_param.chars().any(char::is_control) {
            return Err("source.query_param must be non-blank and contain no control characters");
        }
        let authority = self
            .base_url
            .split_once("://")
            .and_then(|(_, rest)| rest.split(['/', '?', '#']).next());
        if authority.is_none_or(|host| host.is_empty() || host.contains('@'))
            || self.base_url.contains('\\')
            || self
                .base_url
                .chars()
                .any(|c| c.is_control() || c.is_whitespace())
            || !Url::parse(&self.base_url).is_ok_and(|url| url.has_host())
        {
            return Err("source.base_url must be an absolute URL with a host and no credentials");
        }
        if self.token_status(&self.base_url) != Ok(Some(false)) {
            return Err("source.base_url must omit the managed query parameter");
        }
        Ok(())
    }

    pub fn compose(&self, token: &str) -> String {
        let pair = form_urlencoded::Serializer::new(String::new())
            .append_pair(&self.query_param, token)
            .finish();
        let (before_fragment, fragment) = split_at_delimiter(&self.base_url, '#');
        let separator = if before_fragment.contains('?') {
            '&'
        } else {
            '?'
        };
        format!("{before_fragment}{separator}{pair}{fragment}")
    }

    // Compare the URL spelling exactly, except for the one managed query parameter.
    pub fn token_status(&self, text: &str) -> Result<Option<bool>, &'static str> {
        let (url, fragment) = split_at_delimiter(text, '#');
        let (base, base_fragment) = split_at_delimiter(&self.base_url, '#');
        let (path, query) = split_at_delimiter(url, '?');
        let (base_path, base_query) = split_at_delimiter(base, '?');
        if path != base_path || fragment != base_fragment {
            return Ok(None);
        }

        let mut count = 0;
        let mut is_set = false;
        let retained = query_parts(query).filter(|part| {
            if form_urlencoded::parse(part.as_bytes())
                .next()
                .is_some_and(|(name, _)| name == self.query_param)
            {
                count += 1;
                is_set = part
                    .split_once('=')
                    .is_some_and(|(_, value)| !value.is_empty());
                false
            } else {
                true
            }
        });
        if !retained.eq(query_parts(base_query)) {
            return Ok(None);
        }
        if count > 1 {
            return Err("duplicate managed URL query parameter");
        }
        Ok(Some(is_set))
    }
}

fn split_at_delimiter(text: &str, delimiter: char) -> (&str, &str) {
    text.split_at(text.find(delimiter).unwrap_or(text.len()))
}

fn query_parts(query: &str) -> impl Iterator<Item = &str> {
    query
        .strip_prefix('?')
        .into_iter()
        .flat_map(|value| value.split('&'))
}
