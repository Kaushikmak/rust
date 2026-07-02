use traits::{NewsArticle, SocialPost, Summary, notify};

fn main() {
    let post: SocialPost = SocialPost {
        username: String::from("kaushik"),
        content: String::from("101 reasons why rust is better then cpp"),
        reply: false,
        repost: false,
    };

    let news: NewsArticle = NewsArticle {
        headline: String::from("breaking new"),
        location: String::from("london"),
        author: String::from("charlie puth"),
        content: String::from("eplison delta"),
    };

    println!("1 new post: {}", post.summarize());

    println!("new news: {}", news.summarize_author());

    notify(&post, &news);
}
