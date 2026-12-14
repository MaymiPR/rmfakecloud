//! A small built-in list of common groceries, for items Paprika has never seen on this account. The Paprika app files
//! such items with a list of its own that other clients cannot read, so the server carries this one as a last resort.
//!
//! Each group names its aisle by keywords, tried in order against the account's own aisle names (as part of the name,
//! whatever the case), so "Produce", "Fruits & Vegetables" and "Fresh Produce" all match the first group. Items are
//! singular; the caller also tries plural forms and the last word of a longer name ("blood orange" finds "orange").

use std::collections::HashMap;

const GROUPS: &[(&[&str], &str)] = &[
    (
        &["produce", "fruit", "vegetable"],
        "apple apricot artichoke arugula asparagus avocado banana basil beet blackberry blueberry broccoli cabbage \
         cantaloupe carrot cauliflower celery cherry chive cilantro clementine corn cucumber dill eggplant garlic ginger \
         grape grapefruit kale kiwi leek lemon lettuce lime mango melon mint mushroom nectarine onion orange papaya \
         parsley peach pear pepper pineapple plantain plum potato pumpkin radish raspberry romaine rosemary scallion \
         shallot spinach squash strawberry tangerine thyme tomato watermelon yam yuca zucchini",
    ),
    (&["dairy", "egg"], "butter buttermilk cheddar cheese cream egg feta ghee margarine milk mozzarella parmesan ricotta yogurt"),
    (&["bakery", "bread"], "bagel baguette bread bun croissant muffin pita roll tortilla"),
    (&["meat", "butcher", "poultry"], "bacon beef brisket chicken chorizo ham lamb pork ribs salami sausage steak turkey"),
    (&["seafood", "fish", "meat"], "cod crab fish lobster salmon scallop shrimp tilapia"),
    (&["frozen"], "ice popsicle waffle"),
    (&["beverage", "drink"], "beer coffee juice lemonade soda tea water wine"),
    (&["baking"], "cornstarch flour sugar vanilla yeast"),
    (&["spice", "season", "baking"], "cinnamon cumin nutmeg oregano paprika pepper salt turmeric"),
    (&["pasta", "rice", "grain"], "couscous lentil noodle pasta penne quinoa rice spaghetti"),
    (&["canned", "can"], "bean broth chickpea soup tuna"),
    (&["condiment", "sauce", "oil"], "honey jam ketchup mayonnaise mustard oil salsa syrup vinegar"),
    (&["snack"], "almond chip cookie cracker nut peanut popcorn pretzel raisin walnut"),
    (&["breakfast", "cereal"], "cereal granola oat oatmeal"),
    (&["household", "cleaning", "paper"], "detergent foil napkin soap sponge towel"),
    (&["personal", "health", "pharmacy"], "deodorant shampoo toothpaste"),
];

/// item -> aisle uid, for the groups that match one of the aisles (uid, name). An earlier group wins when an item is
/// in two (pepper: produce before spices).
pub fn lookup(aisles: &[(String, String)]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (keywords, items) in GROUPS {
        let uid = keywords.iter().find_map(|k| aisles.iter().find(|(_, name)| name.to_lowercase().contains(k)).map(|(uid, _)| uid));
        if let Some(uid) = uid {
            for item in items.split_whitespace() {
                out.entry(item.to_string()).or_insert_with(|| uid.clone());
            }
        }
    }
    out
}
