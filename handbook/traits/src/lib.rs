use std::fmt::Debug;

#[derive(Clone, Debug)]
pub struct NewsArticle {
    pub headline: String,
    pub location: String,
    pub author: String,
    pub content: String,
}

pub struct SocialPost {
    pub username: String,
    pub content: String,
    pub reply: bool,
    pub repost: bool,
}

pub trait Display {
    fn disp(&self) -> String;
}

pub trait Summary {
    fn summarize_author(&self) -> String;

    fn summarize(&self) -> String {
        format!("(Read more from {}...)", self.summarize_author())
    }
}

impl Display for SocialPost {
    fn disp(&self) -> String {
        String::from("this is display trait")
    }
}

impl Summary for NewsArticle {
    fn summarize_author(&self) -> String {
        format!("@{}", self.author)
    }
}

impl Summary for SocialPost {
    fn summarize_author(&self) -> String {
        format!("@{}", self.username)
    }
}

pub fn notify<T: Summary + Display, U: Summary + Clone + Debug>(item1: &T, item2: &U) {
    println!("Breaking news! {}", item1.summarize());
    println!("Breaking news! {}", item2.summarize());
}

pub fn noti<T, U>(item1: T, item2: U) -> String
where
    T: Summary + Display,
    U: Summary + Clone + Debug,
{
    String::from("function with where caluse")
}
